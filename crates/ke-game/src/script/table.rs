use std::collections::BTreeMap;
use std::fmt;
use std::sync::LazyLock;

use ke_formats::Game;
use ke_script::{Action, Answer, Args, CALCULATED, Fault, Signature, calculate, signatures};

use super::{Ctx, Handler};

/// A handler in the form in which the table keeps it.
type Stored = Box<dyn Fn(&mut Ctx<'_>, &Args) -> Result<Answer, Fault> + Send + Sync>;

/// Which function does what an action asks for, for one of the games.
///
/// Each family adds its handlers in a function `register` beside them. Where the games differ, both handlers stand there
/// one after the other, and the table takes the one of its game.
pub struct Table {
    game: Game,
    /// The declarations of the game's actions, found by the action.
    declared: BTreeMap<u16, &'static Signature>,
    handlers: BTreeMap<u16, Stored>,
    /// Handlers that take or return something else than the declaration says.
    misfits: Vec<Action>,
}

impl Table {
    /// The table of a game. It is made once.
    pub fn of(game: Game) -> &'static Self {
        static K1: LazyLock<Table> = LazyLock::new(|| Table::new(Game::K1));
        static K2: LazyLock<Table> = LazyLock::new(|| Table::new(Game::K2));
        match game {
            Game::K1 => &K1,
            Game::K2 => &K2,
        }
    }

    fn new(game: Game) -> Self {
        let declared = signatures(game).iter().map(|signature| (signature.action as u16, signature)).collect();
        let mut table = Self { game, declared, handlers: BTreeMap::new(), misfits: Vec::new() };
        crate::register(&mut table);
        table
    }

    /// Adds the handler of an action that works the same in both games.
    pub fn add<P>(&mut self, action: Action, handler: impl Handler<P>) {
        let Some(signature) = self.declared.get(&(action as u16)) else { return };
        if !Self::fits(&handler, signature) {
            self.misfits.push(action);
        }
        self.handlers.insert(action as u16, Box::new(move |ctx, args| handler.call(ctx, args)));
    }

    /// Adds the handler of an action as K1 has it.
    pub fn k1<P>(&mut self, action: Action, handler: impl Handler<P>) {
        if self.game == Game::K1 {
            self.add(action, handler);
        }
    }

    /// Adds the handler of an action as K2 has it.
    pub fn k2<P>(&mut self, action: Action, handler: impl Handler<P>) {
        if self.game == Game::K2 {
            self.add(action, handler);
        }
    }

    /// Adds the actions that the script crate answers itself, because they only calculate.
    pub(super) fn add_calculated(&mut self) {
        let game = self.game;
        for action in CALCULATED {
            let handler = move |ctx: &mut Ctx<'_>, args: &Args| {
                let answer = calculate(game, action, args, &mut ctx.world.random.scripts)?;
                Ok(answer.unwrap_or(Answer::Unset))
            };
            self.handlers.insert(action as u16, Box::new(handler));
        }
    }

    /// Whether somebody has written the handler of an action.
    pub fn has(&self, action: Action) -> bool {
        self.get(action).is_some()
    }

    /// The handler of an action, if somebody has written it.
    pub(super) fn get(&self, action: Action) -> Option<&Stored> {
        self.handlers.get(&(action as u16))
    }

    /// The actions of the game that have no handler, in the order of their numbers, with these numbers.
    pub fn missing(&self) -> impl Iterator<Item = (u16, Action)> {
        let numbered = signatures(self.game).iter().zip(0..);
        numbered.filter(|(signature, _)| !self.has(signature.action)).map(|(s, number)| (number, s.action))
    }

    fn fits<P, H: Handler<P>>(_: &H, signature: &Signature) -> bool {
        H::fits(signature)
    }
}

impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Table({:?}, {} of {} actions)", self.game, self.handlers.len(), self.declared.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_handler_takes_and_returns_what_its_action_declares() {
        for game in [Game::K1, Game::K2] {
            assert_eq!(Table::of(game).misfits, [], "{game:?}");
        }
    }

    #[test]
    fn a_misfit_is_noticed() {
        fn too_few(_: &mut Ctx<'_>) -> i32 {
            0
        }
        fn wrong_result(_: &mut Ctx<'_>, _: i32) -> f32 {
            0.0
        }
        fn extra(_: &mut Ctx<'_>, _: i32, _: Option<i32>) -> i32 {
            0
        }
        let mut table = Table::new(Game::K1);
        table.add(Action::Random, too_few);
        table.add(Action::Random, wrong_result);
        assert_eq!(table.misfits, [Action::Random, Action::Random]);
        table.add(Action::Random, extra);
        assert_eq!(table.misfits.len(), 2, "K1 may lack an optional argument");
    }
}
