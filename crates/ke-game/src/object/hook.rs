use std::collections::BTreeMap;

use ke_formats::ResRef;
use ke_reflect::Reflect;

/// An occasion on which an object runs a script of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub enum Hook {
    /// Every few seconds.
    Heartbeat,
    /// A creature saw or heard another, or lost it.
    Notice,
    /// A Force power or item was used on it.
    SpellCastAt,
    /// Somebody attacked it.
    Attacked,
    /// It lost hit points.
    Damaged,
    /// Its inventory changed.
    Disturbed,
    /// Its combat round is over.
    EndRound,
    /// Somebody spoke to it.
    Dialogue,
    /// The conversation is over.
    EndDialogue,
    /// It came into the world.
    Spawn,
    /// It rested.
    Rested,
    /// It died.
    Death,
    /// A script sent it an event with a number.
    UserDefined,
    /// A door or creature stands in its way.
    Blocked,
    /// It opened.
    Open,
    /// It closed.
    Close,
    /// Its mine was disarmed.
    Disarm,
    /// Its mine went off.
    MineTriggered,
    /// It was locked.
    Lock,
    /// It was unlocked.
    Unlock,
    /// Somebody used it.
    Used,
    /// The player clicked it.
    Click,
    /// Somebody tried to open it while it was locked.
    FailToOpen,
    /// Somebody came in.
    Enter,
    /// Somebody left.
    Exit,
    /// All creatures of an encounter are gone.
    Exhausted,
    /// The module is loaded.
    ModuleLoad,
    /// The module runs for the first time.
    ModuleStart,
    /// The player arrived in the module.
    PlayerEnter,
    /// The player left the module.
    PlayerLeave,
    /// Somebody used an item's special property.
    ActivateItem,
    /// Somebody got an item.
    AcquireItem,
    /// Somebody lost an item.
    LoseItem,
    /// Somebody put on an item.
    EquipItem,
    /// The player's character died.
    PlayerDeath,
    /// The player's character is dying.
    PlayerDying,
    /// The player's character gained a level.
    PlayerLevelUp,
    /// The player rested.
    PlayerRest,
    /// The player pressed the button to come back to life.
    SpawnButton,
}

/// The scripts of an object, by occasion.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Hooks(BTreeMap<Hook, ResRef>);

impl Hooks {
    /// The script for `hook`.
    pub fn get(&self, hook: Hook) -> Option<ResRef> {
        self.0.get(&hook).copied()
    }

    /// Whether there is anything to do every few seconds.
    pub fn has_heartbeat(&self) -> bool {
        self.0.contains_key(&Hook::Heartbeat)
    }

    /// Sets the script for `hook`. An empty name takes it away.
    pub fn set(&mut self, hook: Hook, script: ResRef) {
        if script.is_empty() {
            self.0.remove(&hook);
        } else {
            self.0.insert(hook, script);
        }
    }
}
