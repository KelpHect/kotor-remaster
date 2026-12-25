//! What a person does on the way, whatever it is about: ends movies, and leaves shops and workbenches that nobody asked for.

use ke_frame::{Command, ItemCommand};

use ke_game::item::Screen;
use ke_game::{Time, view};

use super::{Hands, Sight};

/// Clears away what holds the game up and what no line of a route is about.
#[derive(Debug, Default)]
pub(super) struct Habits {
    /// The time when the player last looked.
    last: Option<Time>,
}

impl Habits {
    /// Looks at the screen when time stands still, and does something about it.
    pub(super) fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands) {
        let Sight { world, content, output } = sight;
        let now = world.clock.now();
        if self.last.replace(now) != Some(now) {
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
}
