use std::collections::BTreeMap;

use ke_formats::{Game, ResRef};
use ke_game::script::Table;
use ke_game::{Output, World};
use ke_reflect::Reflect;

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
        for error in &output.failed {
            match error.action {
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

    /// How often anything went wrong.
    pub fn count(&self) -> u32 {
        self.found.values().map(|trouble| trouble.count).sum()
    }
}
