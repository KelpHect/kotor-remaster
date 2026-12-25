//! Containers and what the party wears.

use ke_frame::{Command, ItemCommand, ObjectId};
use ke_game::item::{self, Screen};
use ke_game::object::Object;

use super::{Hands, Progress, Sight, Work};

/// The container that the player looks into.
fn container(sight: Sight<'_>) -> Option<ObjectId> {
    match sight.world.supplies.screen {
        Some(Screen::Container(container)) => Some(container),
        _ => None,
    }
}

/// Whether an item was made from this template. What comes out of a save of the original has no template any more, but its
/// tag, which is nearly always the same.
pub(super) fn is_item(object: &Object, template: &str) -> bool {
    let name = object.template;
    match name.is_empty() {
        true => object.tag().as_bytes().eq_ignore_ascii_case(template.as_bytes()),
        false => name.as_str().eq_ignore_ascii_case(template),
    }
}

/// An item from a template that somebody has.
pub(super) fn find(sight: Sight<'_>, who: ObjectId, template: &str) -> Option<ObjectId> {
    let world = sight.world;
    item::belongings(world, who).find(|id| world.objects.get(*id).is_some_and(|item| is_item(item, template)))
}

/// What an item is called in a report.
fn label(item: &Object) -> String {
    if item.template.is_empty() { item.tag().to_string() } else { item.template.to_string() }
}

/// The items that somebody has, with their numbers.
pub(super) fn describe(sight: Sight<'_>, who: ObjectId) -> String {
    let items = item::belongings(sight.world, who).filter_map(|id| sight.world.objects.get(id));
    let items = items.map(|item| format!("{} x{}", label(item), item.item().map_or(0, |item| item.count)));
    items.collect::<Vec<_>>().join(", ")
}

/// Takes everything out of the container that is open, or opens within some time.
pub(super) fn loot(wanted: &[String], timeout: f32, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let Some(container) = container(sight) else {
        return super::wait(Err("no container is open".to_owned()), elapsed, timeout);
    };
    let items = describe(sight, container);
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
    /// The one that was put on in the last step: its number and its name.
    last: Option<(ObjectId, String)>,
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
                let is_worn = |id: &ObjectId| worn(sight).any(|item| item.id() == *id);
                let carried = item::belongings(sight.world, sight.leader()).filter(|item| !is_worn(item));
                carried.collect::<Vec<_>>().into_iter().rev().collect()
            }
        };
        Self { waiting, last: None, is_needed: template.is_some(), worn: Vec::new() }
    }
}

/// What the leader wears.
fn worn(sight: Sight<'_>) -> impl Iterator<Item = &Object> {
    let leader = sight.world.objects.get(sight.leader()).and_then(|leader| leader.creature());
    let worn = leader.into_iter().flat_map(|leader| leader.goods.worn.iter());
    worn.filter_map(|(_, item)| sight.world.objects.get(item))
}

impl Work for Dressing {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        if let Some((id, name)) = self.last.take() {
            // One of a stack becomes a new object when somebody puts it on.
            if worn(sight).any(|item| item.id() == id || label(item) == name) {
                self.worn.push(name);
            } else if self.is_needed {
                self.last = Some((id, name));
                // A fight or something else that the character does can come first.
                return super::wait(Err("nobody puts it on".to_owned()), elapsed, 5.0);
            }
        } else if self.is_needed && self.waiting.is_empty() {
            return Progress::Failed("the party doesn't have it".to_owned());
        }
        let Some(item) = self.waiting.pop() else { return Progress::Done(self.worn.join(", ")) };
        self.last = sight.world.objects.get(item).map(|object| (item, label(object)));
        hands.give(Command::Item(ItemCommand::PutOn { creature: sight.leader(), item, slot: None }));
        Progress::Going
    }
}
