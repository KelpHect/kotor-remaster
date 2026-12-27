//! What a person does on the way, whatever it is about: ends movies, leaves shops and workbenches that nobody asked for, and
//! goes on with the same companions.

use ke_frame::{Command, ItemCommand};
use ke_game::item::Screen;
use ke_game::{Time, view};

use super::{Hands, Progress, Sight, company, seconds};

/// Clears away what holds the game up and what no line of a route is about.
#[derive(Debug, Default)]
pub(super) struct Habits {
    /// The time when the player last looked, and for how many steps it has stood still.
    last: Option<Time>,
    still: u32,
}

impl Habits {
    /// Looks at the screen when time stands still, and does something about it.
    /// A shop stays open for who has come to trade.
    pub(super) fn go_on(&mut self, is_trading: bool, sight: Sight<'_>, hands: &mut Hands) {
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
        let is_wanted = |screen| match screen {
            Screen::Container(_) => true,
            Screen::Store(_) => is_trading,
            _ => false,
        };
        if world.supplies.screen.is_some_and(|screen| !is_wanted(screen)) {
            hands.give(Command::Item(ItemCommand::Close));
        }
    }

    /// Chooses companions when the game has asked for them for a while. Without any tags those stay who travel along
    /// already. Whether it did.
    pub(super) fn choose_company(&self, tags: &[String], sight: Sight<'_>, hands: &mut Hands) -> bool {
        const PATIENCE: f32 = 2.0;
        seconds(self.still) >= PATIENCE && matches!(company::choose(tags, 0.0, sight, hands, 0.0), Progress::Done(_))
    }
}
