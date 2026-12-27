use std::collections::BTreeSet;

use ke_formats::ResRef;
use ke_frame::{Notice, ObjectId, SoundEvent};
use ke_script::{Action, Answer, Argument, ScriptError};

/// What happened in a step, for everybody outside the game.
#[derive(Debug, Default)]
pub struct Output {
    /// What the audio has to do.
    pub sounds: Vec<SoundEvent>,
    /// What the screens have to tell the player.
    pub notices: Vec<Notice>,
    /// Texts that scripts printed.
    pub printed: Vec<String>,
    /// Scripts that ended early. In tests each one is an error.
    pub failed: Vec<ScriptError>,
    /// Content that the files of the game don't have although something asked for it.
    pub missing: BTreeSet<ResRef>,
    /// Whether a script wants the game to save itself after this step.
    pub save: bool,
    /// Every script and action in their order, when somebody wants to know.
    record: Option<Vec<Happening>>,
}

/// One entry of the record of a step.
#[derive(Clone, Debug, PartialEq)]
pub enum Happening {
    /// A script started.
    Script {
        /// The script.
        script: ResRef,
        /// The object it runs on.
        object: ObjectId,
    },
    /// A piece of a script went on.
    Piece {
        /// The script it is from.
        script: ResRef,
        /// The object it runs on.
        object: ObjectId,
    },
    /// The running script called an action.
    Action(Action),
    /// What the action called last of those that aren't over has given back to the script. The scripts that it started itself
    /// come before that.
    Answer {
        /// The action.
        action: Action,
        /// Where the script calls it, in bytes from the start of its code.
        position: u32,
        /// What the script gave it.
        arguments: Vec<Argument>,
        /// What it answered. Nothing when the script can't go on.
        answer: Option<Answer>,
    },
    /// The script or piece that started last of those that aren't over has ended.
    End,
}

impl Output {
    /// An output that also records every script and action.
    pub fn recording() -> Self {
        Self { record: Some(Vec::new()), ..Self::default() }
    }

    /// Every script and action of the step, in the order in which they ran.
    pub fn happenings(&self) -> &[Happening] {
        self.record.as_deref().unwrap_or_default()
    }

    /// Empties it for the next step and keeps its memory.
    pub fn clear(&mut self) {
        self.sounds.clear();
        self.notices.clear();
        self.printed.clear();
        self.failed.clear();
        self.missing.clear();
        self.save = false;
        if let Some(record) = &mut self.record {
            record.clear();
        }
    }

    pub(crate) fn record(&mut self, happening: impl FnOnce() -> Happening) {
        if let Some(record) = &mut self.record {
            record.push(happening());
        }
    }

    pub(crate) fn failed(&mut self, error: ScriptError) {
        ke_log::warn!("{error}");
        self.failed.push(error);
    }

    pub(crate) fn missing(&mut self, name: ResRef) {
        if self.missing.insert(name) {
            ke_log::warn!("{name} is missing");
        }
    }
}
