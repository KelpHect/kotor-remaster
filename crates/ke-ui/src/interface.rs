use std::mem;

use ke_frame::{DrawList, InterfaceView, ProgramView};
use ke_math::Vec2;

use crate::backdrop::draw_backdrop;
use crate::canvas::Canvas;
use crate::fit::Fit;
use crate::keys;
use crate::panel::{Direction, Event, Outcome, Panel};
use crate::screen::Change;
use crate::source::Library;
use crate::tooltip::Tooltip;
use crate::{Adjust, Answer, Input, Look, Node, Output, PadButton, Placement, Pulse, Screen, Source, Ui};

/// The open screens of a game, the topmost of which has the player's attention.
pub struct Interface {
    library: Library,
    /// The display of the last frame.
    fit: Fit,
    layers: Vec<Layer>,
    /// How many screens have been opened so far.
    opened: u32,
    pointer: Option<Vec2>,
    /// When and where the button went down last, until that was part of a double click.
    last_click: Option<(f64, Vec2)>,
    /// How long it has been running, for everything that pulses.
    seconds: f64,
    shift: bool,
    /// Parts of a notch that the wheel has turned.
    wheel: f32,
    tooltip: Tooltip,
    /// A screen was opened that has never been filled.
    is_new: bool,
    unknown: Vec<String>,
}

/// What the screens show.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// What the program says: settings, saves, movies.
    pub program: &'a ProgramView,
    /// What the running game says. Without one everything in it is empty.
    pub game: &'a InterfaceView,
}

struct Layer {
    /// Tells it from all others that were ever open.
    id: u32,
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
        if let Some([left, top]) = self.panel.corner {
            return (fit.scale * Vec2::new(left as f32, top as f32), fit.scale);
        }
        fit.place(self.look.placement, self.panel.extent())
    }
}

/// Two clicks within this time and way are one double click. The numbers are the usual ones of Windows; those of the
/// original aren't known.
const DOUBLE_CLICK_SECONDS: f64 = 0.5;
const DOUBLE_CLICK_WAY: f32 = 4.0;

/// Loads the layouts of a screen for a display.
fn load(library: &mut Library, fit: &Fit, screen: &dyn Screen) -> Option<Panel> {
    let look = screen.look();
    let mut panel = Panel::load(library, &look, fit.units())?;
    for tag in look.fleeting {
        if let Some(control) = panel.find(tag) {
            panel.controls[control].is_fleeting = true;
        }
    }
    screen.adjust(&mut Adjust { panel: &mut panel, library });
    panel.activate(panel.find(look.first));
    Some(panel)
}

impl Interface {
    /// An interface without any screen.
    pub fn new(source: impl Source + 'static) -> Self {
        Self {
            library: Library::new(Box::new(source)),
            fit: Fit::new([1280, 720]),
            layers: Vec::new(),
            opened: 0,
            pointer: None,
            last_click: None,
            seconds: 0.0,
            shift: false,
            wheel: 0.0,
            tooltip: Tooltip::default(),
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
        let Some(panel) = load(&mut self.library, &self.fit, &*screen) else { return };
        self.opened += 1;
        let (id, look) = (self.opened, screen.look());
        self.layers.push(Layer { id, screen, look, panel, answer: None, old_pointer: None, is_first: true });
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
    pub fn frame(&mut self, view: View, inputs: &[Input], seconds: f32, size: [u32; 2]) -> (DrawList, Output) {
        self.resize(size);
        let mut output = Output::default();
        self.seconds += f64::from(seconds);
        if self.is_new {
            self.update(view, &Outcome::default(), 0.0, &mut output);
        }
        // Each input meets the screens as the one before left them.
        for input in inputs {
            let outcome = self.handle(*input);
            self.update(view, &outcome, 0.0, &mut output);
        }
        let point = self.point();
        if let Some(top) = self.top() {
            self.layers[top].panel.tick(seconds, point);
        }
        self.tooltip.tick(seconds, self.pointer);
        self.update(view, &Outcome::default(), seconds, &mut output);
        (self.draw(view), output)
    }

    /// Lays out anew what depends on the size of the display.
    fn resize(&mut self, size: [u32; 2]) {
        let fit = Fit::new(size);
        if self.fit == fit {
            return;
        }
        self.fit = fit;
        for layer in self.layers.iter_mut().filter(|layer| layer.look.placement == Placement::Spread) {
            if let Some(panel) = load(&mut self.library, &fit, &*layer.screen) {
                layer.panel = panel;
            }
        }
    }

    /// The screen that the player works with: the topmost one, but for those that only show something.
    fn top(&self) -> Option<usize> {
        self.layers.iter().rposition(|layer| !layer.look.is_passive)
    }

    /// The lowest screen that isn't covered by another.
    fn lowest_seen(&self) -> usize {
        self.layers.iter().rposition(|layer| layer.look.backdrop.is_some()).unwrap_or(0)
    }

    /// The screen that the player works with in words, from the top to the bottom, and then those that only show something.
    pub fn describe(&self) -> Vec<Node> {
        let mut nodes = Vec::new();
        let passive = self.layers.iter().skip(self.lowest_seen()).filter(|layer| layer.look.is_passive);
        for layer in self.top().map(|top| &self.layers[top]).into_iter().chain(passive) {
            let (origin, scale) = layer.place(&self.fit);
            let panel = &layer.panel;
            for index in panel.reading_order() {
                panel.controls[index].describe(panel.active == Some(index), origin, scale, &mut nodes);
            }
        }
        nodes
    }

    /// Where the pointer is on the panel that the player works with, in its own units.
    fn point(&self) -> Option<[i32; 2]> {
        let (origin, scale) = self.layers[self.top()?].place(&self.fit);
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

    fn handle(&mut self, input: Input) -> Outcome {
        let mut outcome = Outcome::default();
        match input {
            Input::PointerMoved(place) => self.pointer = Some(place),
            Input::PointerLeft => self.pointer = None,
            Input::KeyDown { key: keys::LEFT_SHIFT | keys::RIGHT_SHIFT, .. } => self.shift = true,
            Input::KeyUp(keys::LEFT_SHIFT | keys::RIGHT_SHIFT) => self.shift = false,
            Input::ButtonDown | Input::RightButtonDown | Input::Wheel(_) => self.tooltip.interrupt(),
            _ => {}
        }
        let is_double = input == Input::ButtonDown && self.is_double_click();
        let point = self.point();
        let Some(top) = self.top() else { return outcome };
        let panel = &mut self.layers[top].panel;
        match input {
            Input::PointerMoved(_) | Input::PointerLeft => {
                panel.pointer_moved(point, &mut outcome);
                self.tooltip.pointer_moved(panel.hovered);
            }
            Input::ButtonDown => panel.button_down(point, is_double, &mut outcome),
            Input::ButtonUp => panel.button_up(point, &mut outcome),
            Input::RightButtonDown => panel.right_button_down(point, &mut outcome),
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
            Input::PadDown { button, is_repeat } => match button {
                PadButton::A if !is_repeat => panel.accept(&mut outcome),
                PadButton::B => outcome.goes_back = !is_repeat,
                PadButton::Up => panel.go(Direction::Up, &mut outcome),
                PadButton::Down => panel.go(Direction::Down, &mut outcome),
                PadButton::Left => panel.go(Direction::Left, &mut outcome),
                PadButton::Right => panel.go(Direction::Right, &mut outcome),
                PadButton::ScrollUp => panel.scroll_text(-1),
                PadButton::ScrollDown => panel.scroll_text(1),
                button => outcome.pad = (!is_repeat).then_some(button),
            },
            Input::Letter(letter) => panel.type_letter(Event::Typed(letter), &mut outcome),
            Input::KeyUp(_) => {}
        }
        outcome
    }

    /// Runs the screens that can be seen, and opens and closes screens as they ask for.
    fn update(&mut self, view: View, outcome: &Outcome, seconds: f32, output: &mut Output) {
        self.is_new = false;
        output.sounds.extend(&outcome.sounds);
        let nothing = Outcome::default();
        let (mut asked, mut changes) = (Vec::new(), Vec::new());
        let (top, lowest) = (self.top(), self.lowest_seen());
        for (number, layer) in self.layers.iter_mut().enumerate().skip(lowest) {
            let (origin, scale) = layer.place(&self.fit);
            layer.panel.corner = None;
            for control in &mut layer.panel.controls {
                control.reset();
            }
            let mut ui = Ui {
                program: view.program,
                game: view.game,
                seconds,
                is_first: mem::take(&mut layer.is_first),
                display: self.fit.units(),
                is_shift_down: self.shift,
                place: (origin / self.fit.scale, scale / self.fit.scale),
                panel: &mut layer.panel,
                library: &mut self.library,
                outcome: if Some(number) == top { outcome } else { &nothing },
                answer: layer.answer.take(),
                changes: &mut asked,
                output,
                unknown: &mut self.unknown,
            };
            for tag in layer.look.unused {
                ui.hide(tag);
            }
            layer.screen.update(&mut ui);
            changes.extend(asked.drain(..).map(|change| (layer.id, change)));
            layer.panel.entered = None;
            if let Some(target) = layer.panel.pointer_target.take() {
                let (origin, scale) = layer.place(&self.fit);
                let place = layer.panel.controls[target].extent();
                let middle = Vec2::new((place.left + place.width / 2) as f32, (place.top + place.height / 2) as f32);
                layer.old_pointer = self.pointer.replace(origin + middle * scale);
                output.pointer = self.pointer;
            }
        }
        if changes.is_empty() {
            return;
        }
        for (id, change) in changes {
            match change {
                Change::Open(screen) => self.push(screen),
                Change::OpenOnce(screen) => {
                    let layout = screen.look().layout;
                    if self.open_layouts().all(|open| open != layout) {
                        self.push(screen);
                    }
                }
                Change::Close(answer) => self.close(id, answer, output),
            }
        }
        // The new screens need their contents before the pointer can find anything on them.
        self.update(view, &nothing, 0.0, output);
        let point = self.point();
        if let Some(top) = self.top() {
            let panel = &mut self.layers[top].panel;
            panel.settle_pointer(point);
            self.tooltip.pointer_moved(None);
            self.tooltip.pointer_moved(panel.hovered);
        }
    }

    fn close(&mut self, id: u32, answer: Option<Answer>, output: &mut Output) {
        let Some(number) = self.layers.iter().position(|layer| layer.id == id) else { return };
        if let Some(place) = self.layers.remove(number).old_pointer {
            self.pointer = Some(place);
            output.pointer = Some(place);
        }
        if let Some(below) = number.checked_sub(1) {
            self.layers[below].answer = answer;
        }
    }

    fn draw(&mut self, view: View) -> DrawList {
        let mut list = DrawList::default();
        let pulse = Pulse::at(self.seconds);
        let (fit, top, lowest) = (self.fit, self.top(), self.lowest_seen());
        if let Some(kind) = self.layers.get(lowest).and_then(|layer| layer.look.backdrop) {
            draw_backdrop(&mut list, &mut self.library, &fit, kind);
        }
        for layer in self.layers.iter_mut().skip(lowest) {
            let (origin, scale) = layer.place(&fit);
            layer.panel.draw(&mut Canvas::new(&mut list, fit.size, origin, scale), &pulse);
        }
        if view.program.settings.feedback.tooltips
            && let (Some(top), Some(control)) = (top, self.tooltip.shown())
            && let Some(text) = self.layers[top].panel.tooltip(control)
        {
            let mut canvas = Canvas::new(&mut list, fit.size, Vec2::ZERO, fit.scale);
            self.tooltip.draw(&mut self.library, &fit, text, &mut canvas, &pulse);
        }
        list
    }
}
