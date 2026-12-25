//! Containers and what the party wears.

use ke_formats::ResRef;
use ke_frame::{Command, ItemCommand, ObjectId};
use ke_game::item::{self, Screen};

use super::{Hands, Progress, Sight, Work};

/// The container that the player looks into.
fn container(sight: Sight<'_>) -> Option<ObjectId> {
    match sight.world.supplies.screen {
        Some(Screen::Container(container)) => Some(container),
        _ => None,
    }
}

/// An item from a template that somebody has.
fn find(sight: Sight<'_>, who: ObjectId, template: &str) -> Option<ObjectId> {
    item::find_template(sight.world, who, ResRef::new(template)?)
}

/// Takes everything out of the container that is open, or opens within some time.
pub(super) fn loot(wanted: &[String], timeout: f32, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let Some(container) = container(sight) else {
        return super::wait(Err("no container is open".to_owned()), elapsed, timeout);
    };
    let items = item::belongings(sight.world, container).filter_map(|id| sight.world.objects.get(id));
    let items = items.map(|item| format!("{} x{}", item.template, item.item().map_or(0, |item| item.count)));
    let items = items.collect::<Vec<_>>().join(", ");
    if let Some(missing) = wanted.iter().find(|template| find(sight, container, template).is_none()) {
        return Progress::Failed(format!("{missing} isn't in there, but {items}"));
    }
    hands.give(Command::Item(ItemCommand::TakeAll));
    Progress::Done(items)
}

/// Puts one of an item into the container that is open.
pub(super) fn deposit(template: &str, sight: Sight<'_>, hands: &mut Hands) -> Progress {
    if container(sight).is_none() {
        return Progress::Failed("no container is open".to_owned());
    }
    let Some(item) = find(sight, sight.leader(), template) else {
        return Progress::Failed(format!("the party has no {template}"));
    };
    hands.give(Command::Item(ItemCommand::PutIn { item, count: 1 }));
    Progress::Done(String::new())
}

/// Closes the container that is open.
pub(super) fn close(sight: Sight<'_>, hands: &mut Hands) -> Progress {
    if container(sight).is_none() {
        return Progress::Failed("no container is open".to_owned());
    }
    hands.give(Command::Item(ItemCommand::Close));
    Progress::Done(String::new())
}

/// Puts on one item after the other.
#[derive(Debug)]
pub(super) struct Dressing {
    /// The items that are still to put on, the next one last.
    waiting: Vec<ObjectId>,
    /// The one that was put on in the last step.
    last: Option<ObjectId>,
    /// Whether it has to work, because the line names one item.
    is_needed: bool,
    worn: Vec<String>,
}

impl Dressing {
    /// For one item, or for everything that the party carries.
    pub(super) fn new(template: Option<&str>, sight: Sight<'_>) -> Self {
        let waiting = match template {
            Some(template) => find(sight, sight.leader(), template).into_iter().collect(),
            None => {
                let carried = item::belongings(sight.world, sight.leader()).filter(|item| !is_worn(sight, *item));
                carried.collect::<Vec<_>>().into_iter().rev().collect()
            }
        };
        Self { waiting, last: None, is_needed: template.is_some(), worn: Vec::new() }
    }
}

fn is_worn(sight: Sight<'_>, item: ObjectId) -> bool {
    let leader = sight.world.objects.get(sight.leader()).and_then(|leader| leader.creature());
    leader.is_some_and(|leader| leader.goods.worn.slot_of(item).is_some())
}

impl Work for Dressing {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        if let Some(last) = self.last {
            if is_worn(sight, last) {
                self.worn.extend(sight.world.objects.get(last).map(|item| item.template.to_string()));
            } else if self.is_needed {
                // A fight or something else that the character does can come first.
                return super::wait(Err("nobody puts it on".to_owned()), elapsed, 5.0);
            }
        } else if self.is_needed && self.waiting.is_empty() {
            return Progress::Failed("the party doesn't have it".to_owned());
        }
        self.last = self.waiting.pop();
        let Some(item) = self.last else { return Progress::Done(self.worn.join(", ")) };
        hands.give(Command::Item(ItemCommand::PutOn { creature: sight.leader(), item, slot: None }));
        Progress::Going
    }
}
