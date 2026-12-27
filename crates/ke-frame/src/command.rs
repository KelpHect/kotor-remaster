use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{
    CreationCommand, ItemCommand, Lesson, MinigameButton, ObjectId, PartyCommand, PazaakMove, PlanetCommand,
    PlayerAction,
};

/// Something a screen, the console, a tool or a test route wants the game to do.
///
/// Only the game decides whether it is allowed. It runs with the next step and is part of a recording.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Command {
    /// Give a global number a value.
    SetGlobalNumber {
        /// The name in `globalcat.2da`.
        name: String,
        /// The new value.
        value: i32,
    },
    /// Give a global switch a value.
    SetGlobalBoolean {
        /// The name in `globalcat.2da`.
        name: String,
        /// The new value.
        value: bool,
    },
    /// Leave this module for another.
    GoToModule {
        /// The module.
        module: ResRef,
        /// The tag of the waypoint to arrive at. Without one it is the entry of the module.
        waypoint: String,
    },
    /// Control another member of the party.
    Lead {
        /// The creature.
        member: ObjectId,
    },
    /// Let the others of the party wait where they are, or follow again.
    SetSolo {
        /// Whether they wait.
        solo: bool,
    },
    /// Choose a reply of the conversation.
    ChooseReply {
        /// Its place in the list of replies, from 0.
        index: u8,
    },
    /// Go on with the conversation before the line is over.
    SkipLine,
    /// End the movie that plays or the credits, or go to the main menu soon after a defeat.
    SkipMovie,
    /// Run a script as if `object` had called it.
    RunScript {
        /// The script.
        script: ResRef,
        /// The object it runs on.
        object: ObjectId,
    },
    /// Stop the game's time, or let it go on.
    SetPaused(bool),
    /// The player opened a page of the menu, by its place at the top of it, or closed the menu.
    ShowPage(Option<u8>),
    /// Make fights easier or harder: the row in `difficultyopt.2da`, which the player sets in the options.
    SetDifficulty(u8),
    /// Let the player steer the leader away from what it does in a fight, or not: an option.
    SetWalkingInFights(bool),
    /// Start with a new character: six figures to choose from.
    NewCharacter,
    /// Let somebody take a new level with the player's choices.
    LevelUp(ObjectId),
    /// Do something on the pages for a new character or a new level.
    Creation(CreationCommand),
    /// Do something with the party.
    Party(PartyCommand),
    /// Do something on the galaxy map.
    Planet(PlanetCommand),
    /// Do something with an item.
    Item(ItemCommand),
    /// Make something near the leader its target.
    SetTarget(ObjectId),
    /// Make the next thing near the leader its target, or the one before.
    NextTarget {
        /// Whether to go through them from the last one to the first.
        backwards: bool,
    },
    /// Let the leader do something: at once, or in a fight after what it was told before.
    Act {
        /// What to do.
        action: PlayerAction,
        /// To whom or to what. The leader itself, when the action needs nobody else.
        target: ObjectId,
    },
    /// Let the leader forget the last thing it was told to do in a fight.
    TakeBackAction,
    /// End the leader's fight, and let it forget everything it was told to do.
    Disengage,
    /// Let the leader light its blades and whirl its weapon.
    Flourish,
    /// Let the leader hide, or show itself.
    SetHiding(bool),
    /// Make the next member that still stands the leader.
    NextLeader,
    /// Let the player look around with the leader's own eyes, or no longer.
    SetFreeLook(bool),
    /// Remember that the player has had a lesson, so that it doesn't come again.
    EndLesson(Lesson),
    /// Press a button of the race or the turret that goes on.
    Minigame(MinigameButton),
    /// A move in the game of Pazaak that goes on.
    Pazaak(PazaakMove),
}
