use std::sync::Arc;

use ke_frame::{ProgramCommand, ProgramView, Stage};
use ke_math::Vec3;

use crate::control::Kind;
use crate::panel::{Event, Outcome, Panel};
use crate::source::Library;
use crate::{Row, Sound};

/// One screen of a game: a layout, what its controls show, and what they do.
///
/// Everything about how controls look and behave comes from the layout and is the same for all screens. What is left for
/// a screen to say is which value goes into which control, and which command a control gives.
pub trait Screen {
    /// The fixed facts about the screen.
    fn look(&self) -> Look;

    /// Fills the controls and answers the player. It runs after every input and before every frame.
    ///
    /// Before each run every control is as the layout has it, so the screen only says what is different right now.
    fn update(&mut self, ui: &mut Ui);
}

/// The fixed facts about a [`Screen`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The name of the layout.
    pub layout: &'static str,
    /// The control that is lit when the screen opens.
    pub first: &'static str,
    /// Controls of the layout that the original never shows.
    pub unused: &'static [&'static str],
    /// Whether it covers the whole display, so that nothing below it is seen.
    pub covers: bool,
}

/// What a screen does to the stack of open screens.
pub(crate) enum Change {
    Open(Box<dyn Screen>),
    Close,
}

/// What the screens have to say to the program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// What the player asked for.
    pub commands: Vec<ProgramCommand>,
    /// Sounds to play now.
    pub sounds: Vec<Sound>,
}

/// What a screen works with while it is updated: the values to show, its controls, and what the player just did.
///
/// Controls are named by their tags in the layout. A tag that isn't there does nothing and is reported once in the log.
pub struct Ui<'a> {
    /// The values the program shows.
    pub view: &'a ProgramView,
    pub(crate) panel: &'a mut Panel,
    pub(crate) library: &'a mut Library,
    pub(crate) outcome: &'a Outcome,
    /// The player wants to go back.
    pub(crate) goes_back: bool,
    pub(crate) changes: &'a mut Vec<Change>,
    pub(crate) output: &'a mut Output,
    pub(crate) unknown: &'a mut Vec<String>,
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

    /// Whether the player pressed a button that leads back, or the key for it.
    pub fn goes_back(&mut self, tag: &str) -> bool {
        self.pressed(tag) || self.goes_back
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

    /// Gives a control another text.
    pub fn text(&mut self, tag: &str, text: impl Into<Arc<str>>) {
        if let Some(wish) = self.wish(tag) {
            wish.text = Some(text.into());
        }
    }

    /// An entry of the table of all texts.
    pub fn string(&mut self, strref: u32) -> Arc<str> {
        self.library.text(strref)
    }

    /// Gives the text of a control another color.
    pub fn color(&mut self, tag: &str, color: Vec3) {
        if let Some(wish) = self.wish(tag) {
            wish.color = Some(color);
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

    /// Shows a value on a slider. Returns the new one when the player moves it.
    pub fn slider(&mut self, tag: &str, value: i32) -> Option<i32> {
        let control = self.control(tag)?;
        if let Kind::Slider(slider) = &mut self.panel.controls[control].kind
            && slider.given.replace(value) != Some(value)
        {
            slider.value = value;
        }
        if let Some(Event::Moved(value)) = self.event(tag) { Some(value) } else { None }
    }

    /// Fills a list. Returns the row the player pressed.
    pub fn list(&mut self, tag: &str, rows: &[Row]) -> Option<usize> {
        let control = self.control(tag)?;
        let is_active = self.panel.active == Some(control);
        let list = self.panel.controls[control].as_list_mut()?;
        list.show(rows);
        if is_active && list.list.selected.is_none() {
            list.list.select(Some(0));
        }
        if let Some(Event::Row(row)) = self.event(tag) { Some(row) } else { None }
    }

    /// The row of a list that is chosen now.
    pub fn chosen(&mut self, tag: &str) -> Option<usize> {
        let control = self.control(tag)?;
        self.panel.controls[control].as_list()?.list.selected
    }

    /// Shows a text of any length in a list box, which scrolls it when it is too long.
    pub fn description(&mut self, tag: &str, text: impl Into<String>) {
        self.list(tag, &[Row::fitting(text)]);
    }

    /// Lets the player type a text of up to `limit` letters in the place of a label. [`Ui::pressed`] says when it was
    /// accepted.
    pub fn edit(&mut self, tag: &str, text: &mut String, limit: usize) {
        let Some(control) = self.control(tag) else { return };
        for (_, event) in self.outcome.events.iter().filter(|(index, _)| *index == control) {
            match event {
                // These letters could not be part of a file name (K1 0x004184f0).
                Event::Typed('_' | '/' | '\\' | '\0'..' ') => {}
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

    /// The tag of the control that is lit: the one under the pointer or chosen with the keys.
    pub fn lit(&self) -> Option<&str> {
        self.panel.controls.iter().find(|control| control.lit).map(|control| &*control.tag)
    }

    /// Asks the program for something.
    pub fn send(&mut self, command: ProgramCommand) {
        self.output.commands.push(command);
    }

    /// Plays a sound.
    pub fn play(&mut self, sound: Sound) {
        self.output.sounds.push(sound);
    }

    /// Opens a screen on top of this one.
    pub fn open(&mut self, screen: impl Screen + 'static) {
        self.changes.push(Change::Open(Box::new(screen)));
    }

    /// Closes this screen.
    pub fn close(&mut self) {
        self.changes.push(Change::Close);
    }
}
