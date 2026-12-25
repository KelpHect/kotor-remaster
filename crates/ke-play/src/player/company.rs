//! The party: who leads it and whether the others follow.

use ke_frame::{Command, ObjectId};

use super::{Hands, Progress, Sight, wait};

/// Lets another member lead: a companion by its number, or the player's own character.
pub(super) fn lead(companion: Option<i32>, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let party = &sight.world.party;
    let member: Option<ObjectId> = match companion {
        None => Some(party.player),
        Some(number) => {
            let companion = usize::try_from(number).ok().and_then(|number| party.companions.get(number));
            companion.map(|companion| companion.object).filter(|companion| party.contains(*companion))
        }
    };
    let Some(member) = member else { return Progress::Failed("this companion isn't in the party".to_owned()) };
    if party.leader() == member {
        return Progress::Done(String::new());
    }
    if elapsed == 0.0 {
        hands.give(Command::Lead { member });
    }
    wait(Err("the game doesn't allow it".to_owned()), elapsed, 1.0)
}

/// Lets the others wait, or follow again.
pub(super) fn go_alone(solo: bool, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    if sight.world.party.solo == solo {
        return Progress::Done(String::new());
    }
    if elapsed == 0.0 {
        hands.give(Command::SetSolo { solo });
    }
    wait(Err("the game doesn't allow it".to_owned()), elapsed, 1.0)
}
