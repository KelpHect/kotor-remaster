//! What a person does on the way, whatever it is about: ends movies, leaves shops and workbenches that nobody asked for, and
//! goes on with the same companions.

use ke_frame::{Command, ItemCommand, PartyCommand};
use ke_game::item::Screen;
use ke_game::{Time, view};

use super::{Hands, Sight, seconds};

/// Clears away what holds the game up and what no line of a route is about.
#[derive(Debug, Default)]
pub(super) struct Habits {
    /// The time when the player last looked, and for how many steps it has stood still.
    last: Option<Time>,
    still: u32,
}

impl Habits {
    /// Looks at the screen when time stands still, and does something about it.
    pub(super) fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands) {
        let Sight { world, content, output } = sight;
        let now = world.clock.now();
        self.still = if self.last.replace(now) == Some(now) { self.still + 1 } else { 0 };
        if self.still == 0 {
            return;
        }
        if view(world, content, output).movie.is_some() {
            hands.give(Command::SkipMovie);
        }
        // Routes say themselves what they do with containers.
        if world.supplies.screen.is_some_and(|screen| !matches!(screen, Screen::Container(_))) {
            hands.give(Command::Item(ItemCommand::Close));
        }
    }

    /// Goes on with the same companions when the game has asked for a while who comes along.
    pub(super) fn keep_company(&self, sight: Sight<'_>, hands: &mut Hands) {
        const PATIENCE: f32 = 2.0;
        if seconds(self.still) < PATIENCE {
            return;
        }
        let Sight { world, content, output } = sight;
        if let Some(choice) = &view(world, content, output).menu.choice {
            let others = world.party.joined().iter().filter(|number| !choice.required.contains(number));
            let company = choice.required.iter().chain(others).copied().take(2).collect();
            hands.give(Command::Party(PartyCommand::Choose(company)));
        }
    }
}
