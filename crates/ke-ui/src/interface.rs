use std::collections::BTreeSet;
use std::mem;
use std::sync::Arc;

use ke_formats::Game;
use ke_frame::{Command, DrawList, FeedbackSettings, InterfaceView, KeySetting, Notice, ProgramView};
use ke_math::Vec2;

use crate::backdrop::draw_backdrop;
use crate::canvas::Canvas;
use crate::fit::Fit;
use crate::hints::{Hint, Hints};
use crate::keys::{self, KeyMap};
use crate::menu::Habits;
use crate::panel::{Direction, Event, Outcome, Panel};
use crate::screen::{Change, boxed};
use crate::source::Library;
use crate::tooltip::{Target, Tooltip};
use crate::{
    Adjust, Answer, Cursor, Input, Look, NoSight, Node, Output, PadButton, Placement, Pulse, Screen, Sight, Source, Ui,
};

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
    /// The keys that are down.
    down: BTreeSet<u8>,
    /// Which key does what, and the changes of the player that it was made with.
    keys: Option<(Vec<KeySetting>, KeyMap)>,
    /// Whether the game was paused before the open screens stopped it. Nothing while none of them does.
    was_paused: Option<bool>,
    /// What the game was told last about its pause, as long as it doesn't show that yet.
    told_pause: Option<bool>,
    /// Parts of a notch that the wheel has turned.
    wheel: f32,
    tooltip: Tooltip,
    /// A screen was opened that has never been filled.
    is_new: bool,
    unknown: Vec<String>,
    habits: Habits,
    /// Whether the player used a controller last, and not the keys or the mouse.
    uses_pad: bool,
    hints: Hints,
    /// What the topmost screen says about the buttons of a controller.
    pad_hints: Vec<(PadButton, Hint)>,
    /// What was shown of that last.
    explained: Vec<(PadButton, Arc<str>)>,
}

/// What the screens show.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// What the program says: settings, saves, movies.
    pub program: &'a ProgramView,
    /// What the running game says. Without one everything in it is empty.
    pub game: &'a InterfaceView,
    /// What happened in the game since the last frame, in its order.
    pub notices: &'a [Notice],
    /// What the display shows of the world.
    pub sight: &'a dyn Sight,
}

impl<'a> View<'a> {
    /// What there is to show without a world in sight.
    pub fn new(program: &'a ProgramView, game: &'a InterfaceView) -> Self {
        Self { program, game, notices: &[], sight: &NoSight }
    }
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

/// What came of one input, and the screen it happened on.
#[derive(Debug, Default)]
struct Deed {
    layer: Option<u32>,
    outcome: Outcome,
}

/// Two clicks within this time and way are one double click. The numbers are the usual ones of Windows; those of the
/// original aren't known.
const DOUBLE_CLICK_SECONDS: f64 = 0.5;
const DOUBLE_CLICK_WAY: f32 = 4.0;

/// What the game is told about its pause.
fn told_pause(output: &Output) -> Option<bool> {
    output.commands.iter().rev().find_map(|command| match command {
        Command::SetPaused(is_paused) => Some(*is_paused),
        _ => None,
    })
}

/// Loads the layouts of a screen for a display.
fn load(library: &mut Library, fit: &Fit, screen: &dyn Screen) -> Option<Panel> {
    let look = screen.look();
    let mut panel = Panel::load(library, &look, fit)?;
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
        let library = Library::new(Box::new(source));
        Self {
            fit: Fit::new(library.game, [1280, 720], 100),
            library,
            layers: Vec::new(),
            opened: 0,
            pointer: None,
            last_click: None,
            seconds: 0.0,
            down: BTreeSet::new(),
            keys: None,
            was_paused: None,
            told_pause: None,
            wheel: 0.0,
            tooltip: Tooltip::default(),
            is_new: false,
            unknown: Vec::new(),
            habits: Habits::default(),
            uses_pad: false,
            hints: Hints::default(),
            pad_hints: Vec::new(),
            explained: Vec::new(),
        }
    }

    /// Opens a screen on top of the others. A screen whose layout is missing doesn't open.
    pub fn open(&mut self, screen: impl Screen + 'static) {
        self.push(boxed(self.library.game, screen), self.layers.len());
    }

    /// Closes all screens.
    pub fn close_all(&mut self) {
        self.layers.clear();
    }

    /// Closes all screens but those with this layout.
    pub fn close_all_but(&mut self, layout: &str) {
        self.layers.retain(|layer| layer.look.layout == layout);
    }

    /// Opens a screen with so many others below it.
    fn push(&mut self, screen: Box<dyn Screen>, place: usize) {
        let Some(panel) = load(&mut self.library, &self.fit, &*screen) else { return };
        self.opened += 1;
        let (id, look) = (self.opened, screen.look());
        let layer = Layer { id, screen, look, panel, answer: None, old_pointer: None, is_first: true };
        self.layers.insert(place, layer);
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

    /// The layout of the screen that the player works with.
    pub fn top_layout(&self) -> Option<&str> {
        self.top().map(|top| self.layers[top].look.layout)
    }

    /// Whether a screen covers the whole display.
    pub fn covers_world(&self) -> bool {
        self.layers.iter().any(|layer| layer.look.backdrop.is_some())
    }

    /// Tags that screens have asked for and their layouts don't have.
    pub fn unknown_tags(&self) -> &[String] {
        &self.unknown
    }

    /// Shows the screens for one frame: hands them what the player did since the last one, and draws them on a display of
    /// `size` pixels.
    pub fn frame(&mut self, view: View, inputs: &[Input], seconds: f32, size: [u32; 2]) -> (DrawList, Output) {
        self.resize(size, &view.program.settings.feedback);
        self.map_keys(view);
        self.told_pause = self.told_pause.filter(|told| *told != view.game.paused);
        let mut output = Output::default();
        self.seconds += f64::from(seconds);
        // What happened is told once, not for every input.
        let quiet = View { notices: &[], ..view };
        if self.is_new {
            self.update(quiet, &Deed::default(), 0.0, &mut output);
        }
        // Each input meets the screens as the one before left them.
        for input in inputs {
            let deed = self.handle(*input);
            self.update(quiet, &deed, 0.0, &mut output);
        }
        if let Some(pointed) = self.pointed() {
            let point = self.point(pointed);
            self.layers[pointed].panel.tick(seconds, point);
        }
        let help = self.keys.as_ref().and_then(|(_, keys)| keys.key(keys::HELP));
        self.tooltip.tick(seconds, self.pointer, help.is_some_and(|key| self.down.contains(&key)));
        self.update(view, &Deed::default(), seconds, &mut output);
        self.stop_game(view, &mut output);
        (self.draw(view), output)
    }

    /// Learns the keys anew after the player has changed them.
    fn map_keys(&mut self, view: View) {
        let changes = &view.program.settings.keys;
        if self.keys.as_ref().is_none_or(|(old, _)| old != changes)
            && let Some(table) = self.library.table("keymap")
        {
            self.keys = Some((changes.clone(), KeyMap::new(&table, changes)));
        }
    }

    /// Pauses the game while a screen is open that it has to wait for. Afterwards it goes on, unless it was paused before
    /// (K1 0x0062e550, 0x0062e6d0).
    fn stop_game(&mut self, view: View, output: &mut Output) {
        let is_stopped = self.layers.iter().any(|layer| layer.look.stops_game);
        match self.was_paused {
            None if is_stopped => {
                let is_paused = self.is_paused(view, output);
                self.was_paused = Some(is_paused);
                if !is_paused {
                    output.commands.push(Command::SetPaused(true));
                }
            }
            Some(was_paused) if !is_stopped => {
                self.was_paused = None;
                if !was_paused {
                    output.commands.push(Command::SetPaused(false));
                }
            }
            _ => {}
        }
        self.told_pause = told_pause(output).or(self.told_pause);
    }

    /// Whether the game is paused, or was before a screen stopped it. It takes until the next step before the game shows
    /// what it was told.
    fn is_paused(&self, view: View, output: &Output) -> bool {
        // A pause from before the screens can end while they are open: the game stops the time itself for some of them.
        self.was_paused != Some(false) && told_pause(output).or(self.told_pause).unwrap_or(view.game.paused)
    }

    /// Lays out anew what depends on the size of the display.
    fn resize(&mut self, size: [u32; 2], settings: &FeedbackSettings) {
        let fit = Fit::new(self.library.game, size, settings.interface_size);
        // All open screens change at once (K1 0x0040b420).
        let has_new_letters = self.library.use_small_letters(settings.small_font);
        if self.fit == fit && !has_new_letters {
            return;
        }
        self.fit = fit;
        self.hints.reset();
        let is_fitted = |look: &Look| has_new_letters || look.placement == Placement::Spread || fit.game == Game::K2;
        for layer in self.layers.iter_mut().filter(|layer| is_fitted(&layer.look)) {
            if let Some(panel) = load(&mut self.library, &fit, &*layer.screen)
                && !layer.panel.move_to(&panel)
            {
                layer.panel = panel;
            }
        }
    }

    /// The screen that the player works with: the topmost one, but for those that lie beside it or only show something.
    fn top(&self) -> Option<usize> {
        self.layers.iter().rposition(|layer| !layer.look.is_passive && !layer.look.is_beside)
    }

    /// The screen that the pointer works with: one that lies beside the topmost one, while the pointer is over a button of
    /// it, or else the topmost one.
    fn pointed(&self) -> Option<usize> {
        if let Some(busy) = self.layers.iter().position(|layer| layer.panel.has_mouse()) {
            return Some(busy);
        }
        let first = self.top().map_or(0, |top| top + 1);
        let is_pointed = |number: &usize| {
            let layer = &self.layers[*number];
            layer.look.is_beside && self.point(*number).is_some_and(|point| layer.panel.has_button_at(point))
        };
        (first..self.layers.len()).rev().find(is_pointed).or(self.top())
    }

    /// The lowest screen that isn't covered by another.
    fn lowest_seen(&self) -> usize {
        self.layers.iter().rposition(|layer| layer.look.backdrop.is_some()).unwrap_or(0)
    }

    /// The screen that the player works with in words, from the top to the bottom, and then those that only show something.
    pub fn describe(&self) -> Vec<Node> {
        let mut nodes = Vec::new();
        let seen = self.layers.iter().skip(self.lowest_seen());
        let others = seen.filter(|layer| layer.look.is_passive || layer.look.is_beside);
        for layer in self.top().map(|top| &self.layers[top]).into_iter().chain(others) {
            let (origin, scale) = layer.place(&self.fit);
            let panel = &layer.panel;
            for index in panel.reading_order() {
                panel.controls[index].describe(panel.active == Some(index), origin, scale, &mut nodes);
            }
        }
        nodes
    }

    /// Where the pointer is on the panel of a screen, in its own units.
    fn point(&self, layer: usize) -> Option<[i32; 2]> {
        let (origin, scale) = self.layers[layer].place(&self.fit);
        let point = (self.pointer? - origin) / scale;
        Some([point.x.floor() as i32, point.y.floor() as i32])
    }

    /// What is under the pointer on a screen.
    fn target(&self, layer: usize) -> Option<Target> {
        let Layer { id, panel, .. } = &self.layers[layer];
        let control = panel.hovered?;
        let row = self.point(layer).and_then(|point| panel.row_at(control, point));
        Some(Target { layer: *id, control, row })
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

    fn is_shift_down(&self) -> bool {
        [keys::LEFT_SHIFT, keys::RIGHT_SHIFT].iter().any(|key| self.down.contains(key))
    }

    fn handle(&mut self, input: Input) -> Deed {
        match input {
            Input::PointerMoved(place) => self.pointer = Some(place),
            Input::PointerLeft => self.pointer = None,
            Input::KeyDown { key, .. } => drop(self.down.insert(key)),
            Input::KeyUp(key) => drop(self.down.remove(&key)),
            Input::ButtonDown | Input::RightButtonDown | Input::Wheel(_) => self.tooltip.interrupt(),
            _ => {}
        }
        match input {
            Input::PadDown { .. } | Input::PadSteers => self.uses_pad = true,
            Input::PadGone | Input::KeyDown { .. } | Input::ButtonDown | Input::RightButtonDown | Input::Wheel(_) => {
                self.uses_pad = false;
            }
            Input::PointerMoved(_)
            | Input::PointerLeft
            | Input::ButtonUp
            | Input::RightButtonUp
            | Input::KeyUp(_)
            | Input::Letter(_) => {}
        }
        match input {
            Input::KeyDown { .. } | Input::KeyUp(_) | Input::Letter(_) | Input::PadDown { .. } => {
                self.handle_keys(input)
            }
            Input::PadSteers => Deed::default(),
            _ => self.handle_mouse(input),
        }
    }

    fn handle_mouse(&mut self, input: Input) -> Deed {
        let mut outcome = Outcome::default();
        let is_double = input == Input::ButtonDown && self.is_double_click();
        let Some(pointed) = self.pointed() else { return Deed::default() };
        let point = self.point(pointed);
        if let Input::PointerMoved(_) = input {
            for (_, other) in self.layers.iter_mut().enumerate().filter(|(number, _)| *number != pointed) {
                other.panel.pointer_moved(None, &mut Outcome::default());
            }
        }
        if let Input::PointerMoved(_) | Input::PointerLeft = input {
            self.layers[pointed].panel.pointer_moved(point, &mut outcome);
            self.tooltip.pointer_moved(self.target(pointed));
        }
        let layer = &mut self.layers[pointed];
        match input {
            Input::ButtonDown => layer.panel.button_down(point, is_double, &mut outcome),
            Input::ButtonUp => layer.panel.button_up(point, &mut outcome),
            Input::RightButtonDown => layer.panel.right_button_down(point, &mut outcome),
            Input::RightButtonUp => layer.panel.right_button_up(),
            Input::Wheel(notches) => {
                self.wheel += notches;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                layer.panel.wheel(whole as i32, point, &mut outcome);
            }
            _ => {}
        }
        Deed { layer: Some(layer.id), outcome }
    }

    fn handle_keys(&mut self, input: Input) -> Deed {
        let accepts = matches!(
            input,
            Input::KeyDown { key: keys::ENTER | keys::PAD_ENTER, is_repeat: false }
                | Input::PadDown { button: PadButton::A, is_repeat: false }
        );
        let is_repeat =
            matches!(input, Input::KeyDown { is_repeat: true, .. } | Input::PadDown { is_repeat: true, .. });
        let mut outcome = Outcome { accepts, is_repeat, ..Outcome::default() };
        let is_shift_down = self.is_shift_down();
        let game = self.library.game;
        let Some(top) = self.top() else { return Deed::default() };
        let layer = &mut self.layers[top];
        let takes_tab = layer.look.takes_tab.of(game);
        let panel = &mut layer.panel;
        match input {
            Input::KeyDown { key, is_repeat } => {
                outcome.key = (!is_repeat).then_some(key);
                outcome.held_key = Some(key);
                match key {
                    keys::ESCAPE => outcome.goes_back = !is_repeat,
                    _ if layer.look.takes_keys => {}
                    keys::ENTER | keys::PAD_ENTER if !is_repeat => panel.accept(&mut outcome),
                    keys::UP => panel.go(Direction::Up, &mut outcome),
                    keys::DOWN => panel.go(Direction::Down, &mut outcome),
                    keys::LEFT => panel.go(Direction::Left, &mut outcome),
                    keys::RIGHT => panel.go(Direction::Right, &mut outcome),
                    keys::BACKSPACE => panel.type_letter(Event::Erased, &mut outcome),
                    keys::TAB if is_shift_down => panel.cycle(-1, &mut outcome),
                    keys::TAB if !takes_tab => panel.cycle(1, &mut outcome),
                    _ => {}
                }
            }
            Input::PadDown { button, is_repeat } => match button {
                button if layer.look.takes_keys => outcome.pad = (!is_repeat).then_some(button),
                PadButton::A if !is_repeat => panel.accept(&mut outcome),
                PadButton::B => outcome.goes_back = !is_repeat,
                PadButton::Up => panel.go(Direction::Up, &mut outcome),
                PadButton::Down => panel.go(Direction::Down, &mut outcome),
                PadButton::Left => panel.go(Direction::Left, &mut outcome),
                PadButton::Right => panel.go(Direction::Right, &mut outcome),
                PadButton::ScrollUp => panel.scroll_text(-1),
                PadButton::ScrollDown => panel.scroll_text(1),
                // Not every control can be reached with the cross.
                PadButton::LeftTrigger => panel.cycle(-1, &mut outcome),
                PadButton::RightTrigger => panel.cycle(1, &mut outcome),
                button => outcome.pad = (!is_repeat).then_some(button),
            },
            Input::Letter(letter) => panel.type_letter(Event::Typed(letter), &mut outcome),
            _ => {}
        }
        Deed { layer: Some(layer.id), outcome }
    }

    /// Runs the screens that can be seen, and opens and closes screens as they ask for.
    fn update(&mut self, view: View, deed: &Deed, seconds: f32, output: &mut Output) {
        self.is_new = false;
        output.sounds.extend(&deed.outcome.sounds);
        (output.cursor, output.hum, output.track) = (Cursor::default(), None, None);
        let nothing = Outcome::default();
        let (mut asked, mut changes) = (Vec::new(), Vec::new());
        let (top, pointed, lowest) = (self.top(), self.pointed(), self.lowest_seen());
        let (is_shift_down, is_paused) = (self.is_shift_down(), self.is_paused(view, output));
        let keys = self.keys.as_ref().map(|(_, keys)| keys);
        self.pad_hints.clear();
        let mut no_hints = Vec::new();
        for (number, layer) in self.layers.iter_mut().enumerate().skip(lowest) {
            let (origin, scale) = layer.place(&self.fit);
            layer.panel.reset();
            let mut ui = Ui {
                program: view.program,
                game: view.game,
                notices: view.notices,
                sight: view.sight,
                seconds,
                is_first: mem::take(&mut layer.is_first),
                display: self.fit.units(),
                is_shift_down,
                is_paused,
                place: (origin / self.fit.scale, scale / self.fit.scale),
                scale: self.fit.scale,
                fit: self.fit,
                pointer: self.pointer,
                is_top: Some(number) == top,
                has_pointer: Some(number) == pointed,
                keys,
                down: &self.down,
                panel: &mut layer.panel,
                library: &mut self.library,
                outcome: if deed.layer == Some(layer.id) { &deed.outcome } else { &nothing },
                answer: layer.answer.take(),
                changes: &mut asked,
                output,
                boxes: layer.look.boxes,
                unknown: &mut self.unknown,
                habits: &mut self.habits,
                hints: if Some(number) == top { &mut self.pad_hints } else { &mut no_hints },
            };
            for tag in layer.look.unused.iter().filter(|tag| ui.has(tag)).collect::<Vec<_>>() {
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
        let before = (self.opened, self.layers.len());
        for (id, change) in changes {
            match change {
                Change::Open(screen) => self.push(screen, self.layers.len()),
                Change::OpenOnce(screen) => {
                    let layout = screen.look().layout;
                    if self.open_layouts().all(|open| open != layout) {
                        self.push(screen, self.layers.len());
                    }
                }
                Change::OpenBeside(screen) => {
                    let below = self.layers.iter().position(|layer| layer.id == id);
                    let layout = screen.look().layout;
                    if self.open_layouts().all(|open| open != layout) {
                        self.push(screen, below.map_or(self.layers.len(), |below| below + 1));
                    }
                }
                Change::Close(answer) => self.close(id, answer, output),
            }
        }
        // A screen can ask again and again for one that is open already.
        if before == (self.opened, self.layers.len()) {
            return;
        }
        // The new screens need their contents before the pointer can find anything on them.
        self.update(View { notices: &[], ..view }, &Deed::default(), 0.0, output);
        if let Some(pointed) = self.pointed() {
            let point = self.point(pointed);
            self.layers[pointed].panel.settle_pointer(point);
            self.tooltip.pointer_moved(None);
            self.tooltip.pointer_moved(self.target(pointed));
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
        let (fit, lowest) = (self.fit, self.lowest_seen());
        if let Some(kind) = self.layers.get(lowest).and_then(|layer| layer.look.backdrop) {
            draw_backdrop(&mut list, &mut self.library, &fit, kind);
        }
        for layer in self.layers.iter_mut().skip(lowest) {
            let (origin, scale) = layer.place(&fit);
            layer.panel.draw(&mut Canvas::new(&mut list, &fit, origin, scale), &pulse);
        }
        if view.program.settings.feedback.tooltips
            && let Some(target) = self.tooltip.shown()
            && let Some(layer) = self.layers.iter().find(|layer| layer.id == target.layer)
            && let Some(text) = layer.panel.tooltip(target.control)
        {
            let mut canvas = Canvas::new(&mut list, &fit, Vec2::ZERO, fit.scale);
            self.tooltip.draw(&mut self.library, &fit, text, &mut canvas, &pulse);
        }
        self.explained = if self.uses_pad { self.shown_hints() } else { Vec::new() };
        if !self.explained.is_empty() {
            let mut canvas = Canvas::new(&mut list, &fit, Vec2::ZERO, fit.scale);
            self.hints.draw(&mut self.library, &fit, &self.explained, &mut canvas, &pulse);
        }
        list
    }

    /// What the buttons of the controller do now, in words. What can't be done isn't there.
    fn shown_hints(&mut self) -> Vec<(PadButton, Arc<str>)> {
        let Some(top) = self.top() else { return Vec::new() };
        let layer = &self.layers[top];
        let mut hints = Vec::new();
        if !layer.look.takes_keys && !self.pad_hints.iter().any(|(_, hint)| *hint == Hint::Own) {
            hints.extend(Hints::usual(&mut self.library));
        }
        for (button, hint) in self.pad_hints.drain(..) {
            let text = match hint {
                Hint::Text(text) => Some(text),
                Hint::Control(control) => layer.panel.label_of(control),
                Hint::Own => None,
            };
            if let Some(text) = text {
                hints.retain(|(other, _)| *other != button);
                hints.push((button, text));
            }
        }
        hints
    }

    /// Whether the player used a controller last, and not the keys or the mouse.
    pub fn uses_controller(&self) -> bool {
        self.uses_pad
    }

    /// The buttons of a controller that the display explains now, with what they do.
    pub fn explained_buttons(&self) -> &[(PadButton, Arc<str>)] {
        &self.explained
    }
}
