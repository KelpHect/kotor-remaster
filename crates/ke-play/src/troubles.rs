use std::collections::BTreeMap;

use ke_formats::{Game, ResRef};
use ke_game::script::Table;
use ke_game::{Output, World};
use ke_reflect::Reflect;
use ke_script::{Fault, ScriptError};

/// What went wrong while a game went on, each kind of trouble once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Troubles {
    found: BTreeMap<(TroubleKind, String), Trouble>,
}

/// What sort of thing went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
pub enum TroubleKind {
    /// A script called an action that nobody has written yet, and ended there.
    NoHandler,
    /// A script ended early for another reason.
    Fault,
    /// The files of the game don't have something that was asked for.
    NoFile,
    /// A script of the game goes wrong, and does so in the original, too.
    OfTheGame,
}

/// Something that went wrong, and how often.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Trouble {
    /// What sort of thing.
    pub kind: TroubleKind,
    /// The action, the script with the place in it, or the file.
    pub what: String,
    /// How often.
    pub count: u32,
    /// The module in which it happened first.
    pub module: ResRef,
    /// The step in which it happened first.
    pub step: u64,
}

impl Troubles {
    /// Takes in what a step told.
    pub fn collect(&mut self, game: Game, world: &World, output: &Output) {
        let mut was_excused = false;
        for error in &output.failed {
            if let Some(why) = excuse(game, error) {
                self.add(world, TroubleKind::OfTheGame, why.to_owned());
                was_excused = true;
                continue;
            }
            // Scripts that start each other share one count of instructions, so the first one ends with the second.
            was_excused &= error.fault == Fault::InstructionLimit;
            match error.action {
                _ if was_excused => {}
                Some(action) if !Table::of(game).has(action) => {
                    self.add(world, TroubleKind::NoHandler, action.to_string());
                }
                _ => self.add(world, TroubleKind::Fault, error.to_string()),
            }
        }
        for name in &output.missing {
            self.add(world, TroubleKind::NoFile, name.to_string());
        }
    }

    fn add(&mut self, world: &World, kind: TroubleKind, what: String) {
        let trouble = self.found.entry((kind, what.clone())).or_insert_with(|| Trouble {
            kind,
            what,
            count: 0,
            module: world.module.name,
            step: world.clock.step(),
        });
        trouble.count += 1;
    }

    /// Everything that was found, what happened most often first.
    pub fn list(&self) -> Vec<Trouble> {
        let mut list: Vec<Trouble> = self.found.values().cloned().collect();
        list.sort_by_key(|trouble| std::cmp::Reverse(trouble.count));
        list
    }

    /// How often a script ended early that shouldn't.
    pub fn failures(&self) -> u32 {
        let is_failure = |trouble: &&Trouble| matches!(trouble.kind, TroubleKind::NoHandler | TroubleKind::Fault);
        self.found.values().filter(is_failure).map(|trouble| trouble.count).sum()
    }
}

/// What a script does that goes wrong in the original, too.
///
/// KOTOR 1: when a conversation has come to a good end, every creature of the area runs its script for that (0x005a0a40).
/// Commoners then look for the nearest one who is hostile, but neutral to them, to run away from him (0x0054b550). The loop
/// goes on to the next one when this one isn't hostile, and ends when he is within 20 metres. It does neither when he is
/// farther away, until the machine stops the script after 131,071 instructions (0x005d2bd0).
fn excuse(game: Game, error: &ScriptError) -> Option<&'static str> {
    const LOOP: std::ops::Range<u32> = 81_460..81_822;
    let is_there = error.script.as_str() == "k_ai_master" && LOOP.contains(&error.position);
    let is_known = game == Game::K1 && is_there && error.fault == Fault::InstructionLimit;
    is_known.then_some("commoners in k_ai_master who look for ever at somebody hostile more than 20 m away")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_loop_of_the_commoners_is_excused() {
        let error = |script: &str, position: u32, fault: Fault| ScriptError {
            script: ResRef::new(script).expect("a short name"),
            position,
            action: None,
            fault,
        };
        let is_excused = |game, error: ScriptError| excuse(game, &error).is_some();
        assert!(is_excused(Game::K1, error("k_ai_master", 81_619, Fault::InstructionLimit)));
        assert!(!is_excused(Game::K1, error("k_ai_master", 900, Fault::InstructionLimit)));
        assert!(!is_excused(Game::K1, error("k_ai_master", 81_619, Fault::Stack)));
        assert!(!is_excused(Game::K1, error("k_ptar_end", 81_619, Fault::InstructionLimit)));
        assert!(!is_excused(Game::K2, error("k_ai_master", 81_619, Fault::InstructionLimit)));
    }
}
