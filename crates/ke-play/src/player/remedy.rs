//! Medicine. A person can only use it on whoever leads the party, so everybody who needs some leads for a moment.

use ke_frame::{Command, ItemCommand, ObjectId, PlayerAction};
use ke_game::object::{Object, Objects};
use ke_game::{combat, view};

use super::{Hands, Progress, Sight, Work};

/// Looks after the members of the party who are hurt, with what the inventory has.
#[derive(Debug)]
pub(super) struct Healing {
    /// Who has at most this many percent of his hit points gets medicine.
    below: f32,
    /// Who led before somebody else had to, and to whom the player gave the lead last.
    leader: Option<ObjectId>,
    asked: Option<ObjectId>,
    /// What somebody took in the last step, and how many of it there were before.
    taken: Option<(ObjectId, i32)>,
    /// Those for whom there is nothing.
    hopeless: Vec<ObjectId>,
    uses: u32,
}

impl Healing {
    pub(super) fn new(below: f32) -> Self {
        Self { below, leader: None, asked: None, taken: None, hopeless: Vec::new(), uses: 0 }
    }

    /// Those who need medicine and could get it.
    fn patients<'a>(&self, sight: Sight<'a>) -> impl Iterator<Item = &'a Object> {
        let world = sight.world;
        let members = world.party.members().iter().filter(|member| !self.hopeless.contains(member));
        // Nothing helps those who lie on the ground.
        let members = members.filter(|member| !combat::is_out(world, **member));
        let members = members.filter_map(|member| world.objects.get(*member));
        members.filter(|member| member.all_hit_points() as f32 * 100.0 <= self.below * member.max_hit_points as f32)
    }

    /// Does the next thing for the first who can take something now. Whether there was anything to do.
    pub(super) fn tend(&mut self, sight: Sight<'_>, hands: &mut Hands) -> bool {
        if let Some((medicine, before)) = self.taken.take()
            && count(sight, medicine) == before
        {
            // The game doesn't let him take it.
            self.hopeless.push(sight.leader());
        }
        let Some(patient) = self.patients(sight).find(|patient| !rests(sight, patient)) else {
            // The one from before leads again.
            let leader = self.leader.take().filter(|leader| *leader != sight.leader());
            hands.input.commands.extend(leader.map(|member| Command::Lead { member }));
            return leader.is_some();
        };
        let id = patient.id();
        if sight.leader() != id {
            if self.asked == Some(id) {
                // The game doesn't let him lead.
                self.hopeless.push(id);
                return true;
            }
            self.leader.get_or_insert(sight.leader());
            self.asked = Some(id);
            hands.give(Command::Lead { member: id });
            return true;
        }
        self.asked = None;
        let offers = view(sight.world, sight.content, sight.output).playing.actions;
        let offers = offers[1].iter().filter(|offer| offer.hindrance.is_none()).map(|offer| offer.action);
        if let Some(medicine) = medicine(&sight.world.objects, &offers.collect::<Vec<_>>()) {
            self.taken = Some((medicine, count(sight, medicine)));
            self.uses += 1;
            hands.give(Command::Item(ItemCommand::Use(medicine)));
        } else {
            self.hopeless.push(id);
        }
        true
    }
}

/// How many of an item the party has.
fn count(sight: Sight<'_>, item: ObjectId) -> i32 {
    sight.world.objects.get(item).and_then(Object::item).map_or(0, |item| item.count)
}

/// The first medicine that heals among those that the game offers. An antidote is one of them, but only helps against
/// poison.
fn medicine(objects: &Objects, offers: &[PlayerAction]) -> Option<ObjectId> {
    const ANTIDOTE: &[u8] = b"g_i_medeqpmnt04";
    let heals =
        |id: &ObjectId| objects.get(*id).is_some_and(|item| !item.tag().as_bytes().eq_ignore_ascii_case(ANTIDOTE));
    let items = offers.iter().filter_map(|offer| if let PlayerAction::Item(id) = offer { Some(*id) } else { None });
    items.into_iter().find(heals)
}

/// Whether somebody has to wait before he can take the next thing, as after one in a fight.
fn rests(sight: Sight<'_>, patient: &Object) -> bool {
    let until = patient.creature().and_then(|creature| creature.goods.rests_until);
    until.is_some_and(|until| sight.world.clock.now() < until)
}

impl Work for Healing {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, _: f32) -> Progress {
        if self.tend(sight, hands) || self.patients(sight).next().is_some() {
            return Progress::Going;
        }
        Progress::Done(format!("{} used", self.uses))
    }
}

#[cfg(test)]
mod tests {
    use ke_game::World;
    use ke_game::object::Kind;

    use super::*;

    #[test]
    fn an_antidote_does_not_heal() {
        let mut world = World::new(1);
        let mut item = |tag| world.add(Object::new(Kind::Item(Box::default()), tag));
        let (antidote, medpac) = (item("G_I_MEDEQPMNT04"), item("G_I_MEDEQPMNT01"));
        let offers = [antidote, medpac].map(PlayerAction::Item);
        assert_eq!(medicine(&world.objects, &offers), Some(medpac));
        assert_eq!(medicine(&world.objects, &offers[..1]), None);
    }
}
