//! A session in the running program: it makes one step at a time, and another thread opens the module that the party goes to.

use std::mem;
use std::path::Path;
use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::StepInput;
use ke_game::save::OriginalSave;
use ke_game::{Content, Output, World, module, step};

use super::Session;
use crate::files::{Files, Library, PlayError, open_module};
use crate::start::Start;

/// A game between two modules, or on its way into the first one.
#[derive(Debug)]
pub struct Journey {
    files: Files,
    world: World,
    /// What the player did in the step that led away. The step is recorded when the journey is over, because the world of the
    /// recording is in the next module then.
    input: Option<StepInput>,
}

impl Session {
    /// The files of the open game.
    pub fn files(&self) -> Option<&Files> {
        self.files.as_ref()
    }

    /// What happened in the last step.
    pub fn output(&self) -> &Output {
        &self.output
    }

    /// The world for somebody who may change it.
    pub fn world_for_tools(&mut self) -> &mut World {
        self.recorder.remember(&self.world);
        &mut self.world
    }

    /// Makes a step. When [`World::destination`] is set afterwards, the next one needs a [`Journey`] first.
    ///
    /// # Errors
    ///
    /// Fails when the files of the module aren't in memory and can't be read.
    pub fn step(&mut self, input: &StepInput) -> Result<(), PlayError> {
        let Some(files) = &mut self.files else { return Ok(()) };
        self.recorder.look(&self.world);
        let content = files.module(self.world.module.name)?;
        step(&mut self.world, content, input, &mut self.output);
        if self.world.destination.is_none() {
            self.recorder.step(input, &self.world);
        }
        Ok(())
    }

    /// Hands out the game, so that another thread can open the module that the party goes to. `input` is that of the last
    /// step. `None` when the party stays where it is.
    pub fn depart(&mut self, input: StepInput) -> Option<Journey> {
        self.world.destination.as_ref()?;
        let world = mem::replace(&mut self.world, World::new(1));
        Some(Journey { files: self.files.take()?, world, input: Some(input) })
    }

    /// Goes on with a game after its journey.
    pub fn arrive(&mut self, journey: Journey) {
        let Journey { files, world, input } = journey;
        match input {
            Some(input) => self.recorder.step(&input, &world),
            // Another game takes the place of the one before.
            None => *self = Self::default(),
        }
        (self.files, self.world) = (Some(files), world);
    }
}

impl Journey {
    /// Starts a new game, which takes the place of the open one. It reads files.
    ///
    /// # Errors
    ///
    /// Fails when the first module can't be opened.
    pub fn begin(mut files: Files, module: ResRef, seed: u32) -> Result<Self, PlayError> {
        let world = Start::Campaign(module).world(&mut files, Path::new(""), seed)?;
        Ok(Self { files, world, input: None })
    }

    /// Starts a new game before its first module, which takes the place of the open one. The player makes a character there:
    /// see [`Command::NewCharacter`](ke_frame::Command::NewCharacter). It reads files.
    ///
    /// # Errors
    ///
    /// Fails when the files that every module needs can't be read.
    pub fn before_the_first_module(mut files: Files, seed: u32) -> Result<Self, PlayError> {
        let mut world = World::new(seed);
        module::begin(&mut world, files.module(ResRef::default())?);
        Ok(Self { files, world, input: None })
    }

    /// Goes on with a saved world, which takes the place of the open game. It reads files.
    ///
    /// # Errors
    ///
    /// Fails when the module of the world can't be opened.
    pub fn resume(files: Files, world: World) -> Result<Self, PlayError> {
        let mut this = Self { files, world, input: None };
        this.files.module(this.world.module.name)?;
        this.go_on()?;
        Ok(this)
    }

    /// Goes on with a saved game of the original, which takes the place of the open one. It reads files.
    ///
    /// # Errors
    ///
    /// Fails when the module can't be opened or the save makes no sense.
    pub fn restore(mut files: Files, save: &OriginalSave) -> Result<Self, PlayError> {
        let world = save.world(files.module(save.module())?)?;
        Ok(Self { files, world, input: None })
    }

    /// Opens the module that the party goes to. It reads files.
    ///
    /// # Errors
    ///
    /// Fails when the module can't be opened.
    pub fn go_on(&mut self) -> Result<(), PlayError> {
        match self.world.destination.clone() {
            Some(destination) => open_module(&mut self.world, &mut self.files, &destination),
            None => Ok(()),
        }
    }

    /// The world.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The files of the module.
    pub fn content(&self) -> Option<&Arc<Content>> {
        self.files.content()
    }
}
