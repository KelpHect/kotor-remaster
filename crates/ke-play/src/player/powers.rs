//! Force powers that the player lets the leader use, on himself or on somebody else.

use ke_frame::{Command, ObjectId, PlayerAction};
use ke_game::object::{Creature, Object};

use super::walk::{find, hindrance};
use super::{Hands, Progress, Sight, Work};

/// A power that the leader knows, by its number or a part of its label in `spells.2da`.
pub(super) fn known(sight: Sight<'_>, name: &str) -> Option<u16> {
    let leader = leader(sight)?;
    let table = sight.content.table("spells")?;
    let name = name.to_ascii_lowercase();
    let mut powers = leader.sheet.classes.iter().flat_map(|class| class.powers.iter().map(|power| power.0));
    powers.find(|power| {
        let label = table.text(usize::from(*power), table.column("label"));
        power.to_string() == name || label.is_some_and(|label| label.to_ascii_lowercase().contains(&name))
    })
}

/// The Force points that the leader has left.
pub(super) fn points(sight: Sight<'_>) -> i32 {
    leader(sight).map_or(0, Creature::all_force_points)
}

fn leader(sight: Sight<'_>) -> Option<&Creature> {
    sight.world.objects.get(sight.leader()).and_then(Object::creature)
}

/// A line that lets the leader use a power once.
#[derive(Debug)]
pub(super) struct Casting {
    power: u16,
    target: ObjectId,
    /// How many Force points the leader had before, once the player has asked for it.
    before: Option<i32>,
}

impl Casting {
    /// Uses a power on the nearest one with a tag, or on the leader himself.
    pub(super) fn new(power: &str, target: Option<&str>, sight: Sight<'_>) -> Result<Self, String> {
        let power = known(sight, power).ok_or_else(|| format!("the leader doesn't know {power}"))?;
        let target = match target {
            None => sight.leader(),
            Some(tag) => find(sight, tag).ok_or_else(|| format!("nothing here has the tag {tag}"))?.id(),
        };
        Ok(Self { power, target, before: None })
    }
}

impl Work for Casting {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        /// How long the leader may take, in seconds. He may have to walk or to wait for the next round.
        const PATIENCE: f32 = 12.0;
        let points = points(sight);
        if self.before.is_some_and(|before| points < before) {
            return Progress::Done(format!("{points} Force points are left"));
        }
        if elapsed >= PATIENCE {
            return Progress::Failed(
                hindrance(sight).unwrap_or_else(|| format!("nothing came of it, with {points} Force points left")),
            );
        }
        // Somebody who is stunned forgets what he is told.
        let listens = sight.world.objects.get(sight.leader()).is_some_and(|leader| leader.commandable);
        if self.before.is_none() && listens && hindrance(sight).is_none() {
            self.before = Some(points);
            hands.give(Command::Act { action: PlayerAction::Power(self.power), target: self.target });
        }
        Progress::Going
    }
}
