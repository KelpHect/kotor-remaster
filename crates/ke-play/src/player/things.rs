//! Containers and what the party wears.

use ke_frame::{Command, ItemCommand, ObjectId, PlayerAction};
use ke_game::item::{self, Item, Screen, store};
use ke_game::object::Object;
use ke_rules::Slot;

use super::walk::hindrance;
use super::{Hands, Progress, Sight, Work};
use crate::route::Deal;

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

/// Buys or sells some of an item in the shop that is open, or that somebody opens after a talk.
pub(super) fn trade(
    template: &str,
    count: u32,
    deal: Deal,
    sight: Sight<'_>,
    hands: &mut Hands,
    elapsed: f32,
) -> Progress {
    let world = sight.world;
    let Some(Screen::Store(shop)) = world.supplies.screen else {
        return super::wait(Err("no shop is open".to_owned()), elapsed, 30.0);
    };
    let owner = match deal {
        Deal::Buy => shop,
        Deal::Sell => sight.leader(),
    };
    let stacks = item::belongings(world, owner).filter_map(|id| Some((id, world.objects.get(id)?)));
    // No shop takes what the story needs.
    let is_for_sale = |object: &Object| deal == Deal::Buy || !object.plot;
    let stacks = stacks.filter(|(_, object)| is_item(object, template) && is_for_sale(object));
    let pieces = stacks.filter_map(|(id, object)| object.item().map(|item| (id, item)));
    let pieces = pieces.flat_map(|(id, item)| {
        let there = if item.endless { count as usize } else { usize::try_from(item.count).unwrap_or(0) };
        std::iter::repeat_n(id, there)
    });
    let pieces: Vec<ObjectId> = pieces.take(count as usize).collect();
    if pieces.len() < count as usize {
        return Progress::Failed(format!("only {} of {template} in {}", pieces.len(), describe(sight, owner)));
    }
    let price = |id: &ObjectId| match deal {
        Deal::Buy => store::price(world, shop, *id),
        Deal::Sell => store::offer(world, shop, *id),
    };
    let total: u32 = pieces.iter().map(price).sum();
    let credits = world.supplies.purse.credits;
    if deal == Deal::Buy && i64::from(total) > i64::from(credits) {
        return Progress::Failed(format!("that costs {total}, but the party has {credits}"));
    }
    for id in pieces {
        let command = match deal {
            Deal::Buy => ItemCommand::Buy(id),
            Deal::Sell => ItemCommand::Sell(id),
        };
        hands.give(Command::Item(command));
    }
    Progress::Done(format!("for {total} credits"))
}

/// Closes the container or the shop that is open.
pub(super) fn close(sight: Sight<'_>, hands: &mut Hands) -> Progress {
    if !matches!(sight.world.supplies.screen, Some(Screen::Container(_) | Screen::Store(_))) {
        return Progress::Failed("neither a container nor a shop is open".to_owned());
    }
    hands.give(Command::Item(ItemCommand::Close));
    Progress::Done(String::new())
}

/// A line that lets the leader use an item.
#[derive(Debug)]
pub(super) struct Applying {
    item: ObjectId,
    /// The item before that. Whatever is used up shows that it worked.
    before: Item,
    /// What it is for, when it isn't for the leader.
    target: Option<ObjectId>,
    /// How often the player has asked for it, and whether the leader is about it.
    asks: u32,
    is_asked: bool,
    /// Since when the leader has done nothing.
    done: Option<f32>,
}

impl Applying {
    /// Uses an item of the party on the leader or on the nearest object with a tag.
    pub(super) fn new(template: &str, tag: Option<&str>, sight: Sight<'_>) -> Result<Self, String> {
        let objects = &sight.world.objects;
        // Shields only work for who wears them, and what somebody wears comes last.
        let all = item::belongings(sight.world, sight.leader());
        let item = all.filter(|id| objects.get(*id).is_some_and(|item| is_item(item, template))).last();
        let item = item.ok_or_else(|| format!("the party has no {template}"))?;
        let before = objects.get(item).and_then(Object::item).cloned().unwrap_or_default();
        let nearest = |tag: &str| {
            let all = objects.by_tag(tag.as_bytes()).iter().filter_map(|id| objects.get(*id));
            let distance = |object: &Object| (object.position() - sight.place()).length();
            let nearest = all.min_by(|a, b| distance(a).total_cmp(&distance(b)));
            nearest.map(Object::id).ok_or_else(|| format!("nothing has the tag {tag}"))
        };
        Ok(Self { item, before, target: tag.map(nearest).transpose()?, asks: 0, is_asked: false, done: None })
    }
}

impl Work for Applying {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        /// After how many idle seconds nothing comes of it any more, and how often the player asks for it. Somebody who says
        /// something on the way takes the leader's tasks away.
        const ANSWER: f32 = 1.0;
        const ASKS: u32 = 3;
        let item = sight.world.objects.get(self.item).and_then(Object::item);
        if self.is_asked && item != Some(&self.before) {
            return Progress::Done(String::new());
        }
        if let Some(hindrance) = hindrance(sight) {
            return if elapsed < 60.0 { Progress::Going } else { Progress::Failed(hindrance) };
        }
        if !self.is_asked {
            self.is_asked = true;
            self.asks += 1;
            hands.give(match self.target {
                Some(target) => Command::Act { action: PlayerAction::Item(self.item), target },
                None => Command::Item(ItemCommand::Use(self.item)),
            });
            return Progress::Going;
        }
        if sight.world.objects.get(sight.leader()).is_some_and(|leader| !leader.tasks.is_empty()) {
            self.done = None;
            return Progress::Going;
        }
        if elapsed - *self.done.get_or_insert(elapsed) < ANSWER {
            return Progress::Going;
        }
        if self.asks < ASKS {
            (self.is_asked, self.done) = (false, None);
            return Progress::Going;
        }
        Progress::Failed("nothing is used up".to_owned())
    }
}

/// Puts on one item after the other.
#[derive(Debug)]
pub(super) struct Dressing {
    /// The items that are still to put on, the next one last.
    waiting: Vec<ObjectId>,
    /// Where they go. Without it that is where they fit first.
    slot: Option<u8>,
    /// The one that was put on in the last step: its number and its name.
    last: Option<(ObjectId, String)>,
    /// Whether it has to work, because the line names one item.
    is_needed: bool,
    worn: Vec<String>,
}

impl Dressing {
    /// For one item, or for everything that the party carries. A weapon can go to the left hand.
    pub(super) fn new(template: Option<&str>, is_left: bool, sight: Sight<'_>) -> Self {
        let waiting = match template {
            Some(template) => find(sight, sight.leader(), template).into_iter().collect(),
            None => {
                let is_worn = |id: &ObjectId| worn(sight).any(|item| item.id() == *id);
                let carried = item::belongings(sight.world, sight.leader()).filter(|item| !is_worn(item));
                carried.collect::<Vec<_>>().into_iter().rev().collect()
            }
        };
        let slot = is_left.then_some(Slot::LeftWeapon as u8);
        Self { waiting, slot, last: None, is_needed: template.is_some(), worn: Vec::new() }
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
        hands.give(Command::Item(ItemCommand::PutOn { creature: sight.leader(), item, slot: self.slot }));
        Progress::Going
    }
}
