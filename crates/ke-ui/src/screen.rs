use std::collections::BTreeSet;
use std::slice;
use std::sync::Arc;

use ke_formats::{Game, TwoDa};
use ke_frame::{Command, InterfaceView, Notice, ProgramCommand, ProgramView, Stage, Words};
use ke_math::{Vec2, Vec3};

use crate::control::{Control, Kind};
use crate::face::{Face, FaceKind, Frame};
use crate::fit::Fit;
use crate::hints::Hint;
use crate::keys::{self, KeyMap};
use crate::mark::{Mark, Paint};
use crate::menu::Habits;
use crate::message_box::MessageBox;
use crate::panel::{Direction, Event, Outcome, Panel};
use crate::sight::project;
use crate::source::Library;
use crate::text::Text;
use crate::{Alignment, Both, Color, Cursor, Extent, PadButton, Placement, Row, Seen, Sight, Sound, Spot, color};

/// One screen of a game: a layout, what its controls show, and what they do.
///
/// Everything about how controls look and behave comes from the layout and is the same for all screens. What is left for
/// a screen to say is which value goes into which control, and which command a control gives.
pub trait Screen {
    /// The fixed facts about the screen.
    fn look(&self) -> Look;

    /// Changes the layout before it is shown for the first time, where the original does so in its program.
    fn adjust(&self, _layout: &mut Adjust) {}

    /// Fills the controls and answers the player. It runs after every input and before every frame.
    ///
    /// Before each run every control is as the layout has it, so the screen only says what is different right now.
    fn update(&mut self, ui: &mut Ui);

    /// The screen that K2 has in the place of this one, when it is another one. Whoever opens a screen doesn't need to know.
    fn in_k2(self) -> Box<dyn Screen>
    where
        Self: Sized + 'static,
    {
        Box::new(self)
    }
}

/// A screen as a game has it.
pub(crate) fn boxed(game: Game, screen: impl Screen + 'static) -> Box<dyn Screen> {
    match game {
        Game::K1 => Box::new(screen),
        Game::K2 => screen.in_k2(),
    }
}

/// The fixed facts about a [`Screen`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// The name of the layout in K1. K2 has the same ones, and [`Source::layout`](crate::Source::layout) is asked for its
    /// names.
    pub layout: &'static str,
    /// Layouts that are laid over it, such as the bar with the pages of a running game (`top`). Tags are looked for in all of
    /// them. Where one has the same tag as the layout under it, the name of the part before it leads there (`top/LBL_CHAR1`).
    pub parts: &'static [&'static str],
    /// The control that the keys act on when the screen opens. It is lit then, but for a fleeting one.
    pub first: &'static str,
    /// Controls of the layout that the original never shows. Not every game has to have them.
    pub unused: &'static [&'static str],
    /// Buttons that are lit only while the pointer is over them. The control that the keys act on stays as it is then.
    pub fleeting: &'static [&'static str],
    /// The art around it, for a screen that covers the whole display: `back` for most of them. A screen without it leaves
    /// the ones below in sight.
    pub backdrop: Option<&'static str>,
    /// K2: the color of the frames of boxes that this screen opens, if not the usual one (0x0075bbe0).
    pub boxes: Option<Color>,
    /// Where it lies on the display.
    pub placement: Placement,
    /// Whether it only shows something, such as what somebody calls out. The pointer and the keys go to the screen below.
    pub is_passive: bool,
    /// Whether the player goes on with the screen below, as while a box says that the game is paused. The pointer works with
    /// this one only over its buttons, and the keys never do.
    pub is_beside: bool,
    /// Whether the keys and the buttons of a controller go straight to the screen, which has a meaning of its own for them,
    /// instead of leading from control to control. The key that leads back stays one.
    pub takes_keys: bool,
    /// Whether Tab has a meaning of its own for the screen instead of leading to the next control. The games give it to the next
    /// leader. With Shift it still leads from control to control.
    pub takes_tab: Both<bool>,
    /// Whether the game is paused as long as it is open. Screens on top of it don't need to say so again.
    pub stops_game: bool,
}

/// Changes to a layout, for [`Screen::adjust`].
pub struct Adjust<'a> {
    pub(crate) panel: &'a mut Panel,
    pub(crate) library: &'a mut Library,
}

impl Adjust<'_> {
    /// Which game this is. Most screens need only [`Adjust::of_game`].
    pub fn game(&self) -> Game {
        self.library.game
    }

    /// The one of two things that belongs to the game.
    pub fn of_game<T>(&self, both: Both<T>) -> T {
        both.of(self.library.game)
    }

    fn control(&mut self, tag: &str) -> Option<&mut Control> {
        let control = self.panel.find(tag)?;
        Some(&mut self.panel.controls[control])
    }

    fn face(&mut self, tag: &str) -> Option<&mut Face> {
        if let Kind::Face(face) = &mut self.control(tag)?.kind { Some(face) } else { None }
    }

    /// Adds a control that looks like another one of the layout, over all others. The programs of the originals make a few
    /// themselves.
    pub fn copy(&mut self, tag: &str, new: &str) {
        if let Some(control) = self.control(tag).map(|control| control.clone()) {
            let id = self.panel.controls.iter().map(|control| control.id).max().unwrap_or(0) + 1;
            self.panel.add(Control { tag: new.into(), id, links: [-1; 4], ..control });
        }
    }

    /// Adds a control that goes on the row of two others: it looks like the second and lies as far from it as that one lies from
    /// the first.
    pub fn go_on(&mut self, [first, second]: [&str; 2], new: &str) {
        let [Some(from), Some(to)] = [first, second].map(|tag| self.control(tag).map(|control| control.home)) else {
            return;
        };
        self.copy(second, new);
        self.move_by(new, [to.left - from.left, to.top - from.top]);
    }

    /// Lights a button only while the pointer is over it, like those in [`Look::fleeting`].
    pub fn fleeting(&mut self, tag: &str) {
        if let Some(control) = self.control(tag) {
            control.is_fleeting = true;
        }
    }

    /// Makes a label of something that the layout calls a button.
    pub fn as_label(&mut self, tag: &str) {
        if let Some(face) = self.face(tag) {
            face.kind = FaceKind::Label;
        }
    }

    /// Makes a button of something that the layout calls a toggle.
    pub fn as_button(&mut self, tag: &str) {
        if let Some(face) = self.face(tag) {
            face.kind = FaceKind::Button;
        }
    }

    /// Draws a black line around the text of a control.
    pub fn outline(&mut self, tag: &str) {
        if let Some(face) = self.face(tag) {
            face.is_outlined = true;
        }
    }

    /// Lets the text of a control always brighten and dim.
    pub fn pulse_text(&mut self, tag: &str) {
        if let Some(face) = self.face(tag) {
            face.text.pulses = true;
        }
    }

    /// Moves a control to the right and down.
    pub fn move_by(&mut self, tag: &str, way: [i32; 2]) {
        if let Some(control) = self.control(tag) {
            control.home = control.home.moved(way);
        }
    }

    /// Says which control an arrow key leads to from another one.
    pub fn connect(&mut self, tag: &str, direction: Direction, neighbour: &str) {
        let Some(id) = self.control(neighbour).map(|neighbour| neighbour.id) else { return };
        if let Some(control) = self.control(tag) {
            control.links[direction as usize] = id;
        }
    }

    /// Connects controls with the nearest ones of them in every direction, for the arrow keys.
    pub fn connect_all(&mut self, tags: &[String]) {
        let numbers: Vec<usize> = tags.iter().filter_map(|tag| self.panel.find(tag)).collect();
        let controls = &mut self.panel.controls;
        let places: Vec<(i32, Extent)> =
            numbers.iter().map(|number| (controls[*number].id, controls[*number].home)).collect();
        // Twice as far from the corner, so that it is a whole number.
        let middle = |place: &Extent| [2 * place.left + place.width, 2 * place.top + place.height];
        for (number, (_, place)) in numbers.iter().zip(&places) {
            let from = middle(place);
            let nearest = |axis: usize, sign: i32| {
                let ways = places.iter().filter_map(|(id, other)| {
                    let to = middle(other);
                    let along = sign * (to[axis] - from[axis]);
                    let aside = (to[1 - axis] - from[1 - axis]).abs();
                    (along >= [place.width, place.height][axis]).then_some((along + 2 * aside, *id))
                });
                ways.min().map_or(-1, |(_, id)| id)
            };
            controls[*number].links = [nearest(1, -1), nearest(1, 1), nearest(0, -1), nearest(0, 1)];
        }
    }

    /// Lays a label onto a button, which then answers when the pointer is over the label.
    pub fn lay_on(&mut self, tag: &str, button: &str) {
        let Some(id) = self.control(button).map(|button| button.id) else { return };
        if let Some(control) = self.control(tag) {
            control.parent = id;
        }
    }

    /// Lets the player take a button with the mouse, together with the labels that lie on it. [`Ui::dropped`] says where he
    /// lets it go.
    pub fn loosen(&mut self, tag: &str) {
        if let Some(control) = self.control(tag) {
            control.is_loose = true;
        }
    }

    /// Lets a button keep its look when it is lit, under the one it has then, whose filling pulses (K1 0x0067ca80,
    /// 0x0067cd00).
    pub fn glow(&mut self, tag: &str) {
        if let Some(Control { kind: Kind::Face(face), .. }) = self.control(tag) {
            (face.glows, face.lit.fill_pulses) = (true, true);
        }
    }

    /// Lets the words of a button keep their color while it can't be used. In the original only the screens that dim a button
    /// themselves have dim ones, because it takes the color back at once (K1 0x00418db0, 0x00418e00).
    pub fn stay_bright(&mut self, tag: &str) {
        if let Some(Control { kind: Kind::Face(face), .. }) = self.control(tag) {
            face.stays_bright = true;
        }
    }

    /// Lets the filling of a button, or of a row of a list, pulse while it is lit.
    pub fn pulse_filling(&mut self, tag: &str) {
        match self.control(tag).map(|control| &mut control.kind) {
            Some(Kind::Face(face)) => face.lit.fill_pulses = true,
            Some(Kind::List(list)) => list.face.lit.fill_pulses = true,
            _ => {}
        }
    }

    /// Gives a button a sound of its own.
    pub fn press_sound(&mut self, tag: &str, sound: Sound) {
        if let Some(control) = self.control(tag) {
            control.press_sound = Some(sound);
        }
    }

    /// Gives the frame of a control the colors of the interface instead of the layout's. It pulses while it is lit.
    pub fn usual_frame(&mut self, tag: &str) {
        match self.control(tag).map(|control| &mut control.kind) {
            Some(Kind::Face(face)) => {
                (face.plain.color, face.lit.color) = (color::PLAIN, color::LIT);
                face.lit.frame_pulses = true;
            }
            Some(Kind::List(list)) => list.list.border.color = color::PLAIN,
            _ => {}
        }
    }

    /// Lets the frame of a button pulse while it is lit.
    pub fn pulse_frame(&mut self, tag: &str) {
        if let Some(face) = self.face(tag) {
            face.lit.frame_pulses = true;
        }
    }

    /// Gives the frames of the whole screen and of its buttons one color, and the texts of the buttons another.
    pub(crate) fn tint(&mut self, frame: Color, text: Color) {
        self.panel.border.color = frame;
        for control in &mut self.panel.controls {
            if let Kind::Face(face) = &mut control.kind {
                face.plain.color = frame;
                face.text.color = text;
            }
        }
    }

    /// Lets the rows of a list be chosen by a click only, not by pointing at them.
    pub fn choose_by_click(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.needs_click = true;
        }
    }

    /// Lets a list stay where it is when it gets other rows, for lists from which things are taken one by one.
    pub fn stay(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.stays = true;
        }
    }

    /// Gives the rows of a list the look of those in another list.
    pub fn rows_like(&mut self, tag: &str, other: &str) {
        let Some(other) = self.control(other).and_then(|other| other.as_list()) else { return };
        let (face, extent) = (other.face.clone(), other.row_extent);
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            (list.face, list.row_extent) = (face, extent);
        }
    }

    /// Lets every row of a list be as tall as it wants to be, instead of as tall as the tallest one.
    pub fn uneven(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.is_uneven = true;
        }
    }

    /// Leaves out the scroll bar of a list as long as all of its rows are in sight.
    pub fn hide_idle_bar(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.hides_idle_bar = true;
        }
    }

    /// Leaves out the rows of a list that don't fit into it as a whole.
    pub fn whole_rows(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.whole_rows = true;
        }
    }

    /// Turns what a control is filled with, in degrees against the clock.
    pub fn turn(&mut self, tag: &str, angle: f32) {
        if let Some(face) = self.face(tag) {
            (face.plain.angle, face.lit.angle) = (angle, angle);
        }
    }

    /// Lets a list with one tall row be scrolled by single pixels instead of lines.
    pub fn scroll_by_pixel(&mut self, tag: &str) {
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            list.list.scrolls_by_pixel = true;
        }
    }

    /// Gives the texts in a list another font and another place in their rows.
    pub fn row_text(&mut self, tag: &str, font: &str, alignment: Alignment) {
        let font = self.library.font(font);
        if let Some(list) = self.control(tag).and_then(Control::as_list_mut) {
            (list.face.text.font, list.face.text.alignment) = (font, alignment);
        }
    }
}

/// What a screen does to the stack of open screens.
pub(crate) enum Change {
    Open(Box<dyn Screen>),
    /// Only when no screen with the same layout is open.
    OpenOnce(Box<dyn Screen>),
    /// Right above the one that asks, unless it is open already.
    OpenBeside(Box<dyn Screen>),
    Close(Option<Answer>),
}

/// What a screen that was opened to ask something has found out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The player agreed.
    Yes,
    /// The player declined.
    No,
    /// The player typed this.
    Text(String),
}

/// What the screens have to say to the program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// What the player wants the game to do.
    pub commands: Vec<Command>,
    /// What the player wants the program to do.
    pub program: Vec<ProgramCommand>,
    /// Sounds to play now.
    pub sounds: Vec<Sound>,
    /// Where on the display the pointer has to go. The original puts it on a button of every question it asks.
    pub pointer: Option<Vec2>,
    /// What the pointer looks like.
    pub cursor: Cursor,
    /// A sound that is heard again and again as long as this is there.
    pub hum: Option<Hum>,
    /// What is heard instead of the program's own music as long as this is there.
    pub track: Option<Track>,
}

/// A piece of music that a screen plays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    /// The name of its file. Without one there is no music.
    pub name: Option<String>,
    /// Another number for each time that a piece begins, also when it is the same piece again.
    pub number: u32,
    /// Whether it starts again at its end. Otherwise the program says in [`ProgramView::ended_music`] that it is over.
    pub is_looping: bool,
}

/// A sound that a screen makes all the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hum {
    /// The name of the sound.
    pub sound: &'static str,
    /// How loud it is, from 0 to 127.
    pub volume: u8,
}

/// What a screen works with while it is updated: the values to show, its controls, and what the player just did.
///
/// Controls are named by their tags in the layout. A tag that isn't there does nothing and is reported once in the log.
pub struct Ui<'a> {
    /// What the program says: settings, saves, movies.
    pub program: &'a ProgramView,
    /// What the running game says. Without one everything in it is empty.
    pub game: &'a InterfaceView,
    /// What happened in the game since the last frame. A screen hears of everything once.
    pub notices: &'a [Notice],
    /// What the display shows of the world.
    pub sight: &'a dyn Sight,
    /// How much time has passed since the frame before, in seconds. It is 0 when the screen only answers an input.
    pub seconds: f32,
    /// Whether the screen has just been opened and is filled for the first time.
    pub is_first: bool,
    /// Width and height of the display in the units of the layouts.
    pub display: [i32; 2],
    /// Whether the player holds the Shift key.
    pub is_shift_down: bool,
    /// Whether the game is paused, and not only because an open screen stops it.
    pub is_paused: bool,
    /// The place on the display of the panel's upper left corner, and how large a unit of the panel is there. Both are in the
    /// units of [`Ui::display`].
    pub(crate) place: (Vec2, f32),
    /// How many pixels of the display a unit is.
    pub scale: f32,
    pub(crate) fit: Fit,
    /// Where the pointer is, in pixels of the display.
    pub pointer: Option<Vec2>,
    /// Whether the pointer works with this screen.
    pub has_pointer: bool,
    /// Whether the player works with this screen, and not with one on top of it.
    pub is_top: bool,
    pub(crate) keys: Option<&'a KeyMap>,
    pub(crate) down: &'a BTreeSet<u8>,
    pub(crate) panel: &'a mut Panel,
    pub(crate) library: &'a mut Library,
    pub(crate) outcome: &'a Outcome,
    /// What the screen above has answered.
    pub(crate) answer: Option<Answer>,
    pub(crate) changes: &'a mut Vec<Change>,
    pub(crate) output: &'a mut Output,
    /// See [`Look::boxes`].
    pub(crate) boxes: Option<Color>,
    pub(crate) unknown: &'a mut Vec<String>,
    /// What the player looked at last in the menu.
    pub(crate) habits: &'a mut Habits,
    /// See [`Ui::hint`].
    pub(crate) hints: &'a mut Vec<(PadButton, Hint)>,
}

impl Ui<'_> {
    fn control(&mut self, tag: &str) -> Option<usize> {
        let control = self.panel.find(tag);
        if control.is_none() && !self.unknown.iter().any(|unknown| unknown == tag) {
            ke_log::error!("a screen looks for the control {tag}, which its layout doesn't have");
            self.unknown.push(tag.into());
        }
        control
    }

    /// Something the player did to a control.
    fn event(&mut self, tag: &str) -> Option<Event> {
        let control = self.control(tag)?;
        self.outcome.events.iter().find(|(index, _)| *index == control).map(|(_, event)| *event)
    }

    fn wish(&mut self, tag: &str) -> Option<&mut crate::control::Wish> {
        let control = self.control(tag)?;
        Some(&mut self.panel.controls[control].wish)
    }

    /// Whether the player just pressed a button.
    pub fn pressed(&mut self, tag: &str) -> bool {
        self.event(tag) == Some(Event::Pressed)
    }

    /// Whether the player just clicked a button for the second time in a double click.
    pub fn pressed_twice(&mut self, tag: &str) -> bool {
        self.has_event(tag, Event::PressedTwice)
    }

    /// Whether the player just clicked a control with the right mouse button.
    pub fn right_pressed(&mut self, tag: &str) -> bool {
        self.has_event(tag, Event::RightPressed)
    }

    fn has_event(&mut self, tag: &str, event: Event) -> bool {
        self.control(tag).is_some_and(|control| self.outcome.events.contains(&(control, event)))
    }

    /// The tag of the control over which the player has just let go of this one. See [`Adjust::loosen`].
    pub fn dropped(&mut self, tag: &str) -> Option<String> {
        let Some(Event::Dropped(over)) = self.event(tag) else { return None };
        Some(self.panel.controls[over].tag.to_string())
    }

    /// The arrow key that the player pressed while this control had the keys, when it has no neighbour in that direction that
    /// can be used. It comes again while the key is held.
    pub fn beyond(&mut self, tag: &str) -> Option<Direction> {
        // What the arrow keys do there is up to the screen from now on.
        if let Some(control) = self.control(tag)
            && !self.panel.with_own_ways.contains(&control)
        {
            self.panel.with_own_ways.push(control);
        }
        if let Some(Event::Beyond(direction)) = self.event(tag) { Some(direction) } else { None }
    }

    /// Whether the player pressed the key that leads back.
    pub fn wants_back(&self) -> bool {
        self.outcome.goes_back
    }

    /// Whether the player pressed the key that accepts, whatever it acts on.
    pub fn accepts(&self) -> bool {
        self.outcome.accepts
    }

    /// Whether the player pressed a button that leads back, or the key for it.
    pub fn goes_back(&mut self, tag: &str) -> bool {
        self.pressed(tag) || self.wants_back()
    }

    /// The key that just went down, by its scan code.
    pub fn key(&self) -> Option<u8> {
        self.outcome.key
    }

    /// Whether the key for an action just went down. The number is its row in `keymap.2da`.
    pub fn action(&self, action: usize) -> bool {
        self.outcome.key.is_some() && self.keys.and_then(|keys| keys.key(action)) == self.outcome.key
    }

    /// Whether the key for an action just went down, or repeats because it is held.
    pub fn repeats(&self, action: usize) -> bool {
        self.outcome.held_key.is_some() && self.keys.and_then(|keys| keys.key(action)) == self.outcome.held_key
    }

    /// Whether the key for an action is down.
    pub fn holds(&self, action: usize) -> bool {
        self.keys.and_then(|keys| keys.key(action)).is_some_and(|key| self.down.contains(&key))
    }

    /// What the key for an action is called.
    pub fn key_name(&mut self, action: usize) -> Option<Arc<str>> {
        let key = self.keys?.key(action)?;
        let table = self.table("bindablekeys")?;
        let name = table.int(keys::row(key)?, table.column("keynamestrref"))?;
        Some(self.string(name as u32))
    }

    /// A text with the name of the key that does the same, as the explanations of buttons have it (K1 0x00418a90).
    pub fn with_key(&mut self, text: &str, action: usize) -> String {
        match self.key_name(action) {
            Some(key) => format!("{text} : {key}"),
            None => text.into(),
        }
    }

    /// Puts the names of keys into a text that has actions in their places, such as `<Pause>` (K1 0x0041dd30, 0x00674b90). They
    /// are the rows of `stringtokens.2da` that do 25.
    pub fn with_keys(&mut self, text: &str) -> Arc<str> {
        let Some(tokens) = text.contains('<').then(|| self.table("stringtokens")).flatten() else { return text.into() };
        let mut parts = text.split('<');
        let mut whole = String::from(parts.next().unwrap_or_default());
        for part in parts {
            let key = part.split_once('>').and_then(|(name, rest)| {
                let number = |row, column| tokens.int(row, tokens.column(column));
                let is_it = |row: &usize| tokens.text(*row, tokens.column("token")) == Some(name);
                let row = (0..tokens.rows()).find(is_it).filter(|row| number(*row, "actioncode") == Some(25))?;
                let action = usize::try_from(number(row, "default")?).ok()?.checked_sub(keys::FIRST_EVENT)?;
                Some((self.key_name(action).unwrap_or_default(), rest))
            });
            match key {
                Some((key, rest)) => whole.extend([&*key, rest]),
                None => whole.extend(["<", part]),
            }
        }
        whole.into()
    }

    /// Whether a button of a controller just went down that has no meaning of its own: not the ones to accept, to go back
    /// and to move, unless the screen takes them all.
    pub fn pad_pressed(&self, button: PadButton) -> bool {
        self.outcome.pad == Some(button)
    }

    /// Says what a button of a controller does on this screen. That is shown while the player uses one.
    pub(crate) fn hint(&mut self, button: PadButton, text: impl Into<Arc<str>>) {
        self.hints.push((button, Hint::Text(text.into())));
    }

    /// The buttons that choose and lead back on most screens do something else on this one, or nothing.
    pub(crate) fn hides_usual_hints(&mut self) {
        self.hints.push((PadButton::A, Hint::Own));
    }

    /// Whether the player presses a button, or the one of the controller that does the same, which is shown.
    pub(crate) fn pressed_or(&mut self, tag: &str, button: PadButton) -> bool {
        if let Some(control) = self.control(tag) {
            self.hints.push((button, Hint::Control(control)));
        }
        let by_pad = self.pad_pressed(button);
        if by_pad {
            self.play(Sound::CLICK);
        }
        self.pressed(tag) || by_pad
    }

    /// Whether the player just clicked beside all controls.
    pub fn clicked_beside(&self) -> bool {
        self.outcome.is_missed
    }

    /// By how many notches the player just turned the wheel over a control that isn't a list. Away from the player is positive.
    pub fn turned(&mut self, tag: &str) -> i32 {
        let Some(control) = self.control(tag) else { return 0 };
        let notches = |(index, event): &(usize, Event)| match event {
            Event::Turned(notches) if *index == control => Some(*notches),
            _ => None,
        };
        self.outcome.events.iter().find_map(notches).unwrap_or(0)
    }

    /// The tag of the topmost control under the pointer.
    pub fn hovered(&self) -> Option<&str> {
        self.panel.hovered.filter(|_| self.has_pointer).map(|control| &*self.panel.controls[control].tag)
    }

    /// Where the pointer is on a control, in units from its upper left corner, unless another control covers it there.
    pub fn pointer_on(&mut self, tag: &str) -> Option<[i32; 2]> {
        let control = self.control(tag)?;
        self.panel.pointer_on(control).filter(|_| self.has_pointer)
    }

    /// The row of a list under the pointer. What [`Ui::tooltip`] says about the list is about this row.
    pub fn hovered_row(&mut self, tag: &str) -> Option<usize> {
        let control = self.control(tag).filter(|control| self.panel.hovered == Some(*control) && self.has_pointer)?;
        let (origin, scale) = self.place;
        let point = (self.pointer? / self.scale - origin) / scale;
        self.panel.row_at(control, [point.x.floor() as i32, point.y.floor() as i32])
    }

    /// Gives the pointer another look. It lasts for this frame.
    pub fn cursor(&mut self, cursor: Cursor) {
        if self.has_pointer {
            self.output.cursor = cursor;
        }
    }

    /// Where a point of the world is on the display.
    pub fn see(&self, point: Vec3) -> Option<Seen> {
        Some(project(&self.sight.camera()?, self.display, point))
    }

    /// Whether the layout has a control. Those of K2 lack some of K1's.
    pub fn has(&self, tag: &str) -> bool {
        self.panel.find(tag).is_some()
    }

    /// Where the layout has a control.
    pub fn home(&mut self, tag: &str) -> Extent {
        self.control(tag).map_or_else(Extent::default, |control| self.panel.controls[control].home)
    }

    /// The text that a control has in the layout.
    pub fn own_text(&mut self, tag: &str) -> Arc<str> {
        self.control(tag).map_or_else(Default::default, |control| self.panel.controls[control].own_text.clone())
    }

    /// Lays a control on top of all that have a lower level. Without this it is 0.
    pub fn raise(&mut self, tag: &str, level: i32) {
        if let Some(wish) = self.wish(tag) {
            wish.level = level;
        }
    }

    /// How tall a text is in a control of this width.
    pub fn text_height(&mut self, tag: &str, text: &str) -> i32 {
        let Some(control) = self.control(tag) else { return 0 };
        let control = &self.panel.controls[control];
        let (Kind::Face(face) | Kind::Edit(face)) = &control.kind else { return 0 };
        let mut look = face.text.clone();
        look.set(text);
        look.height(face.text_place(control.extent()).width)
    }

    /// Whether a text fits into one line of a control of this width.
    pub fn is_one_line(&mut self, tag: &str, text: &str, width: i32) -> bool {
        let Some(control) = self.control(tag) else { return true };
        let control = &self.panel.controls[control];
        let Kind::Face(face) = &control.kind else { return true };
        let mut look = face.text.clone();
        look.set(text);
        let place = face.text_place(Extent { width, ..control.extent() });
        look.height(place.width) <= look.font.as_ref().map_or(0, |font| font.line_height())
    }

    /// Draws a picture that isn't one of the controls. One that doesn't exist is left out.
    pub fn draw(&mut self, picture: &str, spot: Spot) {
        if let Some(image) = self.library.image(picture) {
            self.panel.marks.push(Mark { spot, what: Paint::Picture(Some(image)) });
        }
    }

    /// Fills a place with a color.
    pub fn fill(&mut self, spot: Spot) {
        self.panel.marks.push(Mark { spot, what: Paint::Picture(None) });
    }

    /// Writes a text that isn't one of the controls.
    pub fn write(&mut self, font: &str, text: &str, alignment: Alignment, spot: Spot) {
        let mut look = Text::new(self.library.font(font), spot.color, alignment, false);
        look.set(text);
        self.panel.marks.push(Mark { spot, what: Paint::Text(Box::new(look)) });
    }

    /// How tall a line of a font is.
    pub fn line_height(&mut self, font: &str) -> i32 {
        self.library.font(font).map_or(0, |font| font.line_height())
    }

    /// The nearest place that begins with a whole pixel, for pictures and texts that follow something in the world.
    pub fn snap(&self, place: Vec2) -> Vec2 {
        let round = |way: f32| (way * self.scale).round() / self.scale;
        Vec2::new(round(place.x), round(place.y))
    }

    /// Hides all controls.
    pub fn hide_all(&mut self) {
        self.panel.controls.iter_mut().for_each(|control| control.wish.hidden = true);
    }

    /// Hides a control.
    pub fn hide(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.hidden = true;
        }
    }

    /// Shows a control as one that can't be used now.
    pub fn disable(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.disabled = true;
        }
    }

    /// Keeps the player from taking a button with the mouse that he can take at other times ([`Adjust::loosen`]).
    pub fn fasten(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.is_fast = true;
        }
    }

    /// Puts a control somewhere else.
    pub fn place(&mut self, tag: &str, place: Extent) {
        if let Some(wish) = self.wish(tag) {
            wish.place = Some(place);
        }
    }

    /// Draws a control a part of a unit beside its place.
    pub fn shift(&mut self, tag: &str, way: Vec2) {
        if let Some(wish) = self.wish(tag) {
            wish.shift = way;
        }
    }

    /// Lets a control keep the shape that the layout made for it, in the middle of its place, on a display to which the
    /// layouts of K2 are stretched. Small controls do so by themselves. Returns where it is then.
    pub fn keep_shape(&mut self, tag: &str) -> Extent {
        let home = self.home(tag);
        let Some(control) = self.control(tag).filter(|_| !self.fit.is_original) else { return home };
        let shape = self.panel.controls[control].shape;
        let vector = |[x, y]: [i32; 2]| Vec2::new(x as f32, y as f32);
        let by = vector([home.width, home.height]) / vector(shape);
        let size = vector(shape) * by.x.min(by.y);
        let (width, height) = (size.x.round() as i32, size.y.round() as i32);
        let (left, top) = (home.left + (home.width - width) / 2, home.top + (home.height - height) / 2);
        let place = Extent::new(left, top, width, height);
        self.place(tag, place);
        place
    }

    /// Gives a control another text.
    pub fn text(&mut self, tag: &str, text: impl Into<Arc<str>>) {
        if let Some(wish) = self.wish(tag) {
            wish.text = Some(text.into());
        }
    }

    /// An entry of the table of all texts, by its place there. A text that the games have in different places has two.
    pub fn string(&mut self, text: impl Into<Both<u32>>) -> Arc<str> {
        self.library.text(text.into().of(self.library.game))
    }

    /// Which game this is. Most screens need only [`Ui::of_game`] and [`Ui::has`].
    pub fn game(&self) -> Game {
        self.library.game
    }

    /// The one of two things that belongs to the game.
    pub fn of_game<T>(&self, both: Both<T>) -> T {
        both.of(self.library.game)
    }

    /// Words of the game.
    pub fn words(&mut self, words: &Words) -> Arc<str> {
        match words {
            Words::Number(strref) => self.library.text(*strref),
            Words::Own(text) => text.as_str().into(),
        }
    }

    /// An entry of the table of all texts with values in the places it has for them.
    pub fn phrase(&mut self, text: impl Into<Both<u32>>, values: &[&str]) -> String {
        let mut text = self.string(text).to_string();
        for (number, value) in values.iter().enumerate() {
            text = text.replace(&format!("<CUSTOM{number}>"), value);
        }
        text
    }

    /// One of the games' tables.
    pub fn table(&mut self, name: &str) -> Option<Arc<TwoDa>> {
        self.library.table(name)
    }

    /// Gives the text of a control, or what a bar is filled with, another color.
    pub fn color(&mut self, tag: &str, color: impl Into<Color>) {
        if let Some(wish) = self.wish(tag) {
            wish.color = Some(color.into());
        }
    }

    /// Shows the text of a control like that of a button that is lit (K1 0x006f70e0). [`Ui::color`] can still give it another
    /// color.
    pub fn mark(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.is_marked = true;
        }
    }

    /// Shows a button as one that does nothing now, though it answers and says why (K1 0x006f2fb0, 0x006c89d0, K2
    /// 0x00854a00).
    pub fn dim(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            (wish.color, wish.tint) = (Some(color::OFF), Some(color::DIM_FRAME));
        }
    }

    /// Gives the frame of a control another color while it isn't lit.
    pub(crate) fn tint(&mut self, tag: &str, frame: Color) {
        if let Some(wish) = self.wish(tag) {
            wish.tint = Some(frame);
        }
    }

    /// Makes a control more or less visible, from 0 to 1.
    pub fn alpha(&mut self, tag: &str, alpha: f32) {
        if let Some(wish) = self.wish(tag) {
            wish.alpha = Some(alpha);
        }
    }

    /// Gives the frame of a control other colors.
    pub fn frame(&mut self, tag: &str, frame: Frame) {
        if let Some(wish) = self.wish(tag) {
            wish.frame = Some(frame);
        }
    }

    /// Shows a control as lit, wherever the player is.
    pub fn light(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.lit = true;
        }
    }

    /// Lets the frame of a control brighten and dim, whether it is lit or not.
    pub fn pulse_frame(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.frame_pulses = true;
        }
    }

    /// Lets the picture of a control that isn't lit brighten and dim.
    pub fn pulse(&mut self, tag: &str) {
        if let Some(wish) = self.wish(tag) {
            wish.pulses = true;
        }
    }

    /// Whether the player holds the mouse button down on a control.
    pub fn is_held(&mut self, tag: &str) -> bool {
        self.control(tag).is_some_and(|control| self.panel.is_held(control))
    }

    /// Whether the player holds the right mouse button down on a control.
    pub fn is_right_held(&mut self, tag: &str) -> bool {
        self.control(tag).is_some_and(|control| self.panel.is_right_held(control))
    }

    /// Lets the keys act on a control from now on.
    pub fn activate(&mut self, tag: &str) {
        let control = self.control(tag);
        self.panel.activate(control);
    }

    /// Fills the whole screen with another picture than its layout says. A picture that doesn't exist changes nothing.
    pub fn background(&mut self, name: &str) {
        if let Some(image) = self.library.image(name) {
            self.panel.border.fill = Some(image);
        }
    }

    /// Shows how full something is.
    pub fn progress(&mut self, tag: &str, value: i32, max: i32) {
        if let Some(control) = self.control(tag)
            && let Kind::Progress(progress) = &mut self.panel.controls[control].kind
        {
            (progress.value, progress.max) = (value, max);
        }
    }

    /// Fills a control with another picture.
    pub fn picture(&mut self, tag: &str, name: &str) {
        let image = self.library.image(name);
        if let Some(wish) = self.wish(tag) {
            wish.fill = Some(image);
        }
    }

    /// Shows whether something is on. Returns the new state when the player switches it.
    pub fn toggle(&mut self, tag: &str, is_on: bool) -> Option<bool> {
        self.wish(tag)?.on = is_on;
        self.pressed(tag).then_some(!is_on)
    }

    /// Shows whether something is on, with a ring as in the options. Returns the new state when the player switches it.
    pub fn check(&mut self, tag: &str, is_on: bool) -> Option<bool> {
        let control = self.control(tag)?;
        if let Kind::Face(face) = &mut self.panel.controls[control].kind {
            face.kind = FaceKind::Check;
        }
        self.toggle(tag, is_on)
    }

    /// Shows one of several values on a button, with another button at each side to go through them. Returns the number of
    /// the new value when the player chooses one. The button for a direction hides at the end of the values.
    pub fn choice(&mut self, [left, middle, right]: [&str; 3], names: &[Both<u32>], value: usize) -> Option<usize> {
        if let Some(name) = names.get(value) {
            let name = self.string(*name);
            self.text(middle, name);
        }
        for (arrow, other) in [(left, value.checked_sub(1)), (right, value.checked_add(1))] {
            match other.and_then(|other| names.get(other)) {
                // Whoever can't see the arrow hears the value it leads to.
                Some(name) => {
                    let name = self.string(*name);
                    self.name(arrow, name);
                }
                None => self.hide(arrow),
            }
        }
        let step = match self.beyond(middle) {
            Some(Direction::Left) => -1,
            Some(Direction::Right) => 1,
            _ => i32::from(self.pressed(right)) - i32::from(self.pressed(left)),
        };
        let new = value.checked_add_signed(step as isize).filter(|new| *new < names.len() && *new != value)?;
        // K1 0x006e68e0.
        self.play(Sound::ENTER);
        Some(new)
    }

    /// Shows a value on a slider. Returns the new one when the player moves it.
    ///
    /// Its name for players who can't see it is the text of its label: that of `SLI_MUSIC` is `LBL_MUSIC`.
    pub fn slider(&mut self, tag: &str, value: i32) -> Option<i32> {
        if let Some(label) = tag.strip_prefix("SLI_").and_then(|name| self.panel.find(&format!("LBL_{name}"))) {
            let name = self.panel.controls[label].own_text.clone();
            self.name(tag, name);
        }
        let control = self.control(tag)?;
        if let Kind::Slider(slider) = &mut self.panel.controls[control].kind
            && slider.given.replace(value) != Some(value)
        {
            slider.value = value;
        }
        if let Some(Event::Moved(value)) = self.event(tag) { Some(value) } else { None }
    }

    /// The next larger size of the interface that makes a difference on this display, in percent of the usual one. After the
    /// largest comes the smallest.
    pub(crate) fn next_size(&self, percent: u8) -> u8 {
        const SIZES: [u8; 6] = [75, 90, 100, 110, 125, 150];
        let scale = |percent| Fit::new(self.fit.game, self.fit.size, percent).scale;
        let larger = SIZES.into_iter().filter(|size| *size > percent);
        let smaller = SIZES.into_iter().filter(|size| *size < percent);
        larger.chain(smaller).find(|size| scale(*size) != scale(percent)).unwrap_or(percent)
    }

    /// Fills a list. Returns the row the player pressed. A list that has been disabled before has no chosen row.
    pub fn list(&mut self, tag: &str, rows: &[Row]) -> Option<usize> {
        let control = self.control(tag)?;
        let is_active = self.panel.active == Some(control);
        // Rows of different heights are measured for the place that the list has now.
        self.panel.controls[control].settle();
        let is_usable = self.panel.controls[control].is_enabled();
        let list = self.panel.controls[control].as_list_mut()?;
        list.show(rows, self.library);
        if !is_usable {
            list.list.select(None);
        } else if is_active && list.list.selected.is_none() {
            list.list.select(Some(0));
        }
        if let Some(Event::Row(row)) = self.event(tag) { Some(row) } else { None }
    }

    /// Chooses a row of a list.
    pub fn choose(&mut self, tag: &str, row: usize) {
        if let Some(control) = self.control(tag)
            && let Some(list) = self.panel.controls[control].as_list_mut()
        {
            list.list.select(Some(row));
            list.column = 0;
        }
    }

    /// The place that a list is scrolled to.
    pub fn scrolled(&mut self, tag: &str) -> i32 {
        let list = self.control(tag).and_then(|control| self.panel.controls[control].as_list());
        list.map_or(0, |list| list.list.first())
    }

    /// Scrolls a list to a place. Says whether the list has it.
    pub fn scroll_to(&mut self, tag: &str, place: i32) -> bool {
        let list = self.control(tag).and_then(|control| self.panel.controls[control].as_list_mut());
        let Some(list) = list else { return false };
        list.list.scroll(place - list.list.first());
        list.list.first() == place
    }

    /// How tall a line of the texts in a list is.
    pub fn row_line_height(&mut self, tag: &str) -> i32 {
        let list = self.control(tag).and_then(|control| self.panel.controls[control].as_list());
        list.and_then(|list| list.face.text.font.as_ref()).map_or(0, |font| font.line_height())
    }

    /// How tall the tallest row of a list wants to be.
    pub fn row_height(&mut self, tag: &str) -> i32 {
        let list = self.control(tag).and_then(|control| self.panel.controls[control].as_list());
        list.map_or(0, |list| list.list.row_height())
    }

    /// The row of a list that is chosen now.
    pub fn chosen(&mut self, tag: &str) -> Option<usize> {
        let control = self.control(tag)?;
        self.panel.controls[control].as_list()?.list.selected
    }

    /// The number of the ability that is chosen in its row, in a list of
    /// [`RowLook::Chain`](crate::RowLook::Chain).
    pub fn column(&mut self, tag: &str) -> usize {
        let list = self.control(tag).and_then(|control| self.panel.controls[control].as_list());
        list.map_or(0, |list| list.column)
    }

    /// Chooses an ability of the chosen row of a list.
    pub fn choose_column(&mut self, tag: &str, column: usize) {
        if let Some(control) = self.control(tag)
            && let Some(list) = self.panel.controls[control].as_list_mut()
        {
            list.column = column;
            list.keep_column();
        }
    }

    /// Shows a text of any length in a list box, which scrolls it when it is too long.
    pub fn description(&mut self, tag: &str, text: impl Into<String>) {
        let row = Row::fitting(text);
        self.list(tag, if row.text.is_empty() { &[] } else { slice::from_ref(&row) });
    }

    /// Lets the player type a text of up to `limit` letters in the place of a label, but none of the `refused` ones.
    /// [`Ui::pressed`] says when it was accepted.
    pub fn edit(&mut self, tag: &str, text: &mut String, limit: usize, refused: &str) {
        let Some(control) = self.control(tag) else { return };
        for (_, event) in self.outcome.events.iter().filter(|(index, _)| *index == control) {
            match event {
                Event::Typed(letter) if letter.is_control() || refused.contains(*letter) => {}
                Event::Typed(letter) if text.chars().count() < limit => text.push(*letter),
                Event::Erased => drop(text.pop()),
                _ => {}
            }
        }
        let is_active = self.panel.active == Some(control);
        let control = &mut self.panel.controls[control];
        if let Kind::Face(face) = &control.kind {
            control.kind = Kind::Edit(face.clone());
        }
        // K1 0x0073e3ec.
        control.wish.text = Some(if is_active { format!("{text}_").into() } else { text.as_str().into() });
    }

    /// Says what a control is called for players who can't see it. Only controls without a text need it.
    pub fn name(&mut self, tag: &str, name: impl Into<Arc<str>>) {
        if let Some(wish) = self.wish(tag) {
            wish.name = Some(name.into());
        }
    }

    /// Explains a control when the pointer rests on it.
    pub fn tooltip(&mut self, tag: &str, text: impl Into<Arc<str>>) {
        if let Some(wish) = self.wish(tag) {
            wish.tooltip = Some(text.into());
        }
    }

    /// Shows a 3D picture in the place of a label.
    pub fn stage(&mut self, tag: &str, stage: Stage) {
        let Some(control) = self.control(tag) else { return };
        let kind = &mut self.panel.controls[control].kind;
        match kind {
            Kind::Stage(_, shown) => **shown = stage,
            Kind::Face(face) => *kind = Kind::Stage(face.clone(), Box::new(stage)),
            _ => {}
        }
    }

    /// The tag of the control that was lit just now, by the pointer, with the keys or because the screen opened.
    pub fn entered(&self) -> Option<&str> {
        self.panel.entered.map(|control| &*self.panel.controls[control].tag)
    }

    /// Puts the upper left corner of the whole screen somewhere else on the display, in units.
    pub fn put(&mut self, corner: [i32; 2]) {
        self.panel.corner = Some(corner);
    }

    /// Where the layout has the upper left corner of the whole screen.
    pub fn corner(&self) -> [i32; 2] {
        let home = self.panel.home();
        [home.left, home.top]
    }

    /// Width and height of the whole screen.
    pub fn size(&self) -> [i32; 2] {
        let extent = self.panel.extent();
        [extent.width, extent.height]
    }

    /// Makes the whole screen larger or smaller, but not its controls.
    pub fn resize(&mut self, [width, height]: [i32; 2]) {
        self.panel.resize(width, height);
    }

    /// Asks the game for something.
    pub fn command(&mut self, command: Command) {
        self.output.commands.push(command);
    }

    /// Asks the program for something.
    pub fn send(&mut self, command: ProgramCommand) {
        self.output.program.push(command);
    }

    /// Plays a sound.
    pub fn play(&mut self, sound: Sound) {
        self.output.sounds.push(sound);
    }

    /// Makes a sound all the time. It lasts for this frame.
    pub fn hum(&mut self, hum: Hum) {
        self.output.hum = Some(hum);
    }

    /// Lets a piece of music be heard instead of that of the program. It lasts for this frame.
    pub fn track(&mut self, track: Track) {
        self.output.track = Some(track);
    }

    /// Opens a screen on top of this one.
    pub fn open(&mut self, screen: impl Screen + 'static) {
        self.changes.push(Change::Open(boxed(self.library.game, screen)));
    }

    /// Opens a screen on top of the others, unless one with the same layout is open.
    pub fn open_once(&mut self, screen: impl Screen + 'static) {
        self.changes.push(Change::OpenOnce(boxed(self.library.game, screen)));
    }

    /// Opens a screen right above this one, unless it is open already. It has to close itself.
    pub fn open_beside(&mut self, screen: impl Screen + 'static) {
        self.changes.push(Change::OpenBeside(boxed(self.library.game, screen)));
    }

    /// Closes this screen.
    pub fn close(&mut self) {
        self.changes.push(Change::Close(None));
    }

    /// Closes this screen and gives the one below an answer.
    pub fn close_with(&mut self, answer: Answer) {
        self.changes.push(Change::Close(Some(answer)));
    }

    /// Tells the player something in a box with one button.
    pub fn tell(&mut self, text: impl Into<Arc<str>>) {
        self.open(MessageBox::new(text.into(), false).framed(self.boxes));
    }

    /// Tells the player something while the game waits, with a picture over the text if there is one.
    pub fn tell_meanwhile(&mut self, text: impl Into<Arc<str>>, icon: Option<&str>) {
        self.open(MessageBox::new(text.into(), false).framed(self.boxes).stopping_game().with_icon(icon));
    }

    /// Asks the player something in a box with two buttons. [`Ui::answer`] has the answer later.
    pub fn ask(&mut self, text: impl Into<Arc<str>>) {
        self.open(MessageBox::new(text.into(), true).framed(self.boxes));
    }

    /// Asks the player something while the game waits.
    pub fn ask_meanwhile(&mut self, text: impl Into<Arc<str>>) {
        self.open(MessageBox::new(text.into(), true).framed(self.boxes).stopping_game());
    }

    /// The answer that a screen opened by this one has just given.
    pub fn answer(&mut self) -> Option<Answer> {
        self.answer.take()
    }

    /// The place of a control on the display, in the units of [`Ui::display`].
    pub fn place_on_display(&mut self, tag: &str) -> Option<Extent> {
        let control = self.control(tag)?;
        let Extent { left, top, width, height } = self.panel.controls[control].extent();
        let (origin, scale) = self.place;
        let along = |start: f32, way: i32| (start + scale * way as f32).round() as i32;
        let (left, right) = (along(origin.x, left), along(origin.x, left + width));
        let (top, bottom) = (along(origin.y, top), along(origin.y, top + height));
        Some(Extent::new(left, top, right - left, bottom - top))
    }

    /// Puts the pointer into the middle of a control.
    pub(crate) fn point_at(&mut self, tag: &str) {
        self.panel.pointer_target = self.control(tag);
    }
}
