//! Using items: who can use what, how it goes, and what is used up.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{PowerId, Race, Skill, Slot};

use super::inventory::{item, item_mut};
use super::mine::{self, Laying, TRAP};
use super::task::Order;
use super::{Item, Property, base, view, wear};
use crate::animation::{self, Animation};
use crate::area;
use crate::clock::Time;
use crate::combat::{self, Forbidden};
use crate::content::Content;
use crate::effect;
use crate::messages::tell;
use crate::object::handling::{self, Deed};
use crate::object::{Object, by_rules};
use crate::party::stealth;
use crate::power::{self, Cast};
use crate::script::Ctx;
use crate::task::{self, Progress, Task};
use crate::world::World;

/// What an item is for, as the slots of the display sort it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// Medicine, and repair for droids.
    Medicine,
    /// Mines, which somebody lays.
    Mine,
    /// Everything else that needs no target.
    Other,
    /// Any of these.
    Any,
}

impl Use {
    fn includes(self, other: Self) -> bool {
        self == Self::Any || self == other
    }
}

/// The kinds of items by the column `itemtype` of `baseitems.2da`, as far as using them goes.
mod kind {
    pub const GRENADE: u8 = 6;
    /// What droids wear on their arms. They have clips of their own for it.
    pub const DROID_GEAR: u8 = 12;
    pub const SHIELD: u8 = 20;
    /// Bracers with a power, and shields. They work when they are worn.
    pub const WORN: [u8; 3] = [DROID_GEAR, 13, SHIELD];
    pub const STIMULANT: u8 = 25;
    pub const REPAIR_KIT: u8 = 26;
    pub const MINE: u8 = 28;
    pub const MEDPAC: u8 = 45;
    /// Medicine for the whole party.
    pub const SQUAD_MEDPAC: u8 = 47;
    /// K2: what fires grenades and rockets from the wrist, and the rockets.
    pub const LAUNCHER: u8 = 48;
    pub const ROCKET: u8 = 49;
}

/// `itempropdef.2da`: it helps to open locks.
const SPIKE: u16 = 37;

/// The text that says that nothing is left of an item.
const EMPTY: u32 = 1434;

/// Texts that say why an item can't be used.
mod refusal {
    /// It is worn.
    pub const WEARABLE: u32 = 42485;
    /// It is no use here.
    pub const USELESS: u32 = 42486;
    pub const FULL_HEALTH: u32 = 42499;
    pub const SQUAD_FULL_HEALTH: u32 = 48494;
}

/// Whether somebody can use an item that needs no target (K1 0x00616520).
pub(crate) fn is_usable(world: &World, content: &Content, who: ObjectId, id: ObjectId, for_: Use) -> bool {
    let Some(object) = world.objects.get(id) else { return false };
    let Some(part) = object.item() else { return false };
    let Some(kind) = base(content, part).map(|base| base.item_type) else { return false };
    let has = |property: u16| part.active().find(|other| other.what.name == property);
    let can_use = || {
        let rules = content.rules()?;
        by_rules(world, content, who, |it| it.can_use(&part.rule(id, rules)))
    };
    let knows_mines = || by_rules(world, content, who, |it| it.can_use_skill(Skill::Demolitions));
    let power = has(Property::POWER);
    // What the story needs works also where nothing else does, and whether it is ready doesn't matter.
    let is_ready = |property: Option<&Property>| object.plot || property.is_none_or(|property| property.ready);
    if world.area.restricted && !object.plot {
        return false;
    }
    let is_k2 = content.game() == Game::K2;
    let is_remedy = match kind {
        kind::MEDPAC | kind::SQUAD_MEDPAC | kind::REPAIR_KIT => for_.includes(Use::Medicine),
        kind::STIMULANT => for_.includes(if is_k2 { Use::Medicine } else { Use::Other }),
        _ => false,
    };
    // The slot of K2 has them when anybody of the party could need them (K2 0x0077b670, 0x007e8830).
    if is_k2 && is_remedy && for_ == Use::Medicine {
        let race = if kind == kind::REPAIR_KIT { Race::DROID } else { Race::HUMAN };
        let is_for = |id: &ObjectId| {
            let member = world.objects.get(*id).and_then(Object::creature);
            member.is_some_and(|member| member.sheet.race == race)
        };
        return !object.plot && is_ready(power) && world.party.members().iter().any(is_for);
    }
    let fits = if is_remedy && !object.plot {
        is_ready(power)
    } else if kind == kind::MINE && for_.includes(Use::Mine) {
        let trap = has(TRAP);
        trap.is_none_or(|trap| trap.ready && knows_mines() == Some(true))
    } else {
        let is_in_place = !kind::WORN.contains(&kind) || wear::is_worn(world, who, id);
        let is_for_oneself = power.and_then(|power| {
            let powers = content.table("spells")?;
            powers.int(power.what.subtype.into(), powers.column("itemtargeting"))
        });
        for_.includes(Use::Other) && is_in_place && power.is_some() && is_ready(power) && is_for_oneself == Some(1)
    };
    fits && can_use() == Some(true)
}

/// Why the player can't use an item on the page for the inventory, as the number of a text (K1 0x006b44d0).
pub(super) fn refusal(world: &World, content: &Content, who: ObjectId, id: ObjectId, is_usable: bool) -> Option<u32> {
    let base = base(content, item(world, id)?)?;
    let is_hurt = |who: ObjectId| view::is_hurt(world, content, who);
    // Medicine also helps against poison.
    let is_poisoned = world.objects.get(who).is_some_and(effect::is_poisoned);
    match base.item_type {
        _ if !is_usable && base.slots != 0 => Some(refusal::WEARABLE),
        _ if !is_usable => Some(refusal::USELESS),
        kind::MEDPAC | kind::REPAIR_KIT if !is_hurt(who) && !is_poisoned => Some(refusal::FULL_HEALTH),
        kind::SQUAD_MEDPAC if !world.party.members().iter().any(|member| is_hurt(*member)) => {
            Some(refusal::SQUAD_FULL_HEALTH)
        }
        _ => None,
    }
}

/// How often a power of an item can be used now, and at most. 0 at most means that it never runs out (K1 0x00555a60,
/// 0x0055a510).
pub(super) fn uses(item: &Item, property: &Property) -> [u16; 2] {
    let (now, full) = (u16::from(item.charges), u16::from(item.max_charges));
    let [left, most] = match property.what.cost_value {
        // These take 5, 4 and 3 charges each time.
        cost @ 2..=4 => [now / (7 - cost), full / (7 - cost)],
        // This takes 2, but the original says how often it could be used if it took 1.
        5 => [now / 2, full],
        6 => [now, full],
        cost @ 8..=12 => [property.left_today.unwrap_or(0).into(), cost - 7],
        14..=18 => [1, 1],
        _ => [0, 0],
    };
    [if property.ready { left } else { 0 }, most]
}

/// Whether a power of an item can't be used now because nothing is left of it.
pub(crate) fn is_used_up(item: &Item, property: &Property) -> bool {
    match property.what.cost_value {
        1 => !property.ready,
        7 | 13 => false,
        _ => uses(item, property)[0] == 0,
    }
}

/// The use of a power of an item, as a task (K1 0x0050f170, K2 0x005b8000).
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "ItemUsage")]
pub struct Usage {
    /// What is used.
    pub item: ObjectId,
    /// The number of the property with the power.
    pub property: u32,
    /// On whom. Nobody, when it is for a place.
    pub target: ObjectId,
    /// Where he is, or the place.
    pub place: Vec3,
    stage: Stage,
}

impl Usage {
    /// Uses the power that this property of an item has, on somebody or at a place.
    pub fn new(item: ObjectId, property: u32, target: ObjectId, place: Vec3) -> Self {
        Self { item, property, target, place, stage: Stage::New }
    }
}

/// How far somebody has got with an item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "ItemUsageStage")]
enum Stage {
    /// His turn has just come.
    #[default]
    New,
    /// He is near enough.
    There,
    /// He has begun.
    Begun,
    /// The power has worked, and only the rest of the clip is missing.
    Done,
}

/// How a kind of item is used.
struct Manner {
    clip: Animation,
    /// The clip after that, once the power works.
    then: Animation,
    /// After how many milliseconds the power works.
    works_after: u32,
    /// After how many all of it is over.
    lasts: u32,
    /// Whether the target plays the clip.
    by_target: bool,
}

/// Lets somebody use a property of an item: a power in one of the next rounds, a spike at a lock, a mine. `number` counts the
/// properties that are used (K1 0x004fc210, 0x004f8c70). Whether he will.
pub fn order_use(ctx: &mut Ctx<'_>, who: ObjectId, id: ObjectId, number: u32, target: ObjectId, place: Vec3) -> bool {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let (Some(part), Some(rules)) = (item(world, id), content.rules()) else { return false };
    let property = part.properties.get(number as usize).filter(|property| property.is_used()).copied();
    let is_built_in = |property: &Property| property.upgrade.is_none_or(|row| part.has_upgrade(row.into()));
    let Some(property) = property.filter(is_built_in) else { return false };
    // In K2 anybody can use medicine and kits on those whom they are for (K2 0x005d3650).
    let kind = base(content, part).map(|base| base.item_type);
    let is_for_others = matches!(kind, Some(kind::STIMULANT | kind::MEDPAC | kind::REPAIR_KIT));
    let user = if content.game() == Game::K2 && is_for_others { target } else { who };
    if by_rules(world, content, user, |it| it.can_use(&part.rule(id, rules))) != Some(true) {
        return false;
    }
    match property.what.name {
        Property::POWER if property.ready => {
            // Who leads the party drops what he is busy with, unless he fights.
            let is_calm = combat::state(&world.objects, who).is_some_and(|state| !state.is_alert());
            if is_calm && world.party.leader() == who {
                task::clear(world, who);
            }
            combat::enlist(ctx, who, Task::Item(Order::Use(Usage::new(id, number, target, place))));
            forfeit(ctx, who, id);
            true
        }
        SPIKE => {
            handling::order(ctx, who, Deed::Unlock { tool: Some((id, number)) }, target);
            true
        }
        TRAP => mine::order(ctx, who, Laying::new(id, target, place)),
        _ => false,
    }
}

/// Duels of K2 can forbid items, or all but shields (K2 0x0057b4c0, 0x0058b360).
fn forfeit(ctx: &mut Ctx<'_>, who: ObjectId, id: ObjectId) {
    let is_shield = kind_of(ctx, id) == Some(kind::SHIELD);
    let deeds = [Some(Forbidden::Item), (!is_shield).then_some(Forbidden::OtherItem)];
    combat::check(ctx.world, who, deeds.into_iter().flatten());
}

/// The leader uses an item because the player wants it. In K1 one that isn't for himself goes to the place where the other
/// one stands, unless it is what a droid wears (K1 0x0060f590, 0x0060f330, K2 0x0077cc80).
pub(crate) fn command_use(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId) {
    let who = ctx.world.party.leader();
    let Some(place) = ctx.world.objects.get(target).map(Object::position) else { return };
    let knows_target = target == who || ctx.content.game() == Game::K2 || wear::is_worn(ctx.world, who, id);
    let target = if knows_target { target } else { ObjectId::INVALID };
    let is_mine = item(ctx.world, id).is_some_and(|part| part.active().any(|property| property.what.name == TRAP));
    if is_mine && !mine::check_room(ctx) {
        return;
    }
    order_use(ctx, who, id, 0, target, place);
}

/// The leader uses an item of the inventory on himself, at once and without a clip. In a fight he can do that once in three
/// seconds (K1 0x004efe30, 0x006b25e0, K2 0x0058b360, 0x008a8480).
pub(super) fn use_now(ctx: &mut Ctx<'_>, id: ObjectId) {
    const PAUSE: u64 = 3000;
    let (world, content, who) = (&*ctx.world, ctx.content, ctx.world.party.leader());
    let is_usable = is_usable(world, content, who, id, Use::Any);
    if !is_usable || refusal(world, content, who, id, is_usable).is_some() || has_used(world, who) {
        return;
    }
    let is_power = |property: &Property| property.what.name == Property::POWER;
    let Some(number) = item(world, id).and_then(|part| part.properties.iter().position(is_power)) else { return };
    let place = world.objects.get(who).map(Object::position).unwrap_or_default();
    let Some(cast) = cast(ctx, who, &Usage::new(id, number as u32, who, place)) else { return };
    if let Some(state) = combat::state_mut(&mut ctx.world.objects, who) {
        state.targets.powered = who;
    }
    power::release(ctx, who, &cast);
    forfeit(ctx, who, id);
    spend(ctx.world, ctx.content, id, number);
    let now = ctx.world.clock.now();
    if let Some(creature) = ctx.world.objects.get_mut(who).and_then(Object::creature_mut)
        && creature.combat.is_alert()
    {
        creature.goods.rests_until = Some(now + PAUSE);
    }
}

/// Whether somebody has to wait before he uses the next item from the inventory.
pub(crate) fn has_used(world: &World, who: ObjectId) -> bool {
    let creature = world.objects.get(who).and_then(Object::creature);
    creature.and_then(|creature| creature.goods.rests_until).is_some_and(|until| world.clock.now() < until)
}

/// What happens when the power works.
fn cast(ctx: &Ctx<'_>, who: ObjectId, usage: &Usage) -> Option<Cast> {
    let property = item(ctx.world, usage.item)?.properties.get(usage.property as usize)?;
    let power = PowerId(launched(ctx, who, property.what.subtype));
    ctx.content.rules()?.power(power)?;
    Some(Cast { power, target: usage.target, place: usage.place, item: usage.item })
}

/// K2: grenades and rockets do something else when somebody fires them from his wrist (K2 0x00576430).
fn launched(ctx: &Ctx<'_>, who: ObjectId, power: u16) -> u16 {
    if ctx.content.game() == Game::K1 || !has_launcher(ctx, who) {
        return power;
    }
    match power {
        87..=95 => power + 159,
        186 | 187 => power + 69,
        _ => power,
    }
}

fn has_launcher(ctx: &Ctx<'_>, who: ObjectId) -> bool {
    let worn = ctx.world.objects.get(who).and_then(Object::creature).map(|creature| &creature.goods.worn);
    let is_one = |slot| {
        let part = item(ctx.world, worn?.get(slot)?)?;
        base(ctx.content, part).map(|base| base.item_type == kind::LAUNCHER)
    };
    [Slot::RightArm, Slot::LeftArm].into_iter().any(|slot| is_one(slot) == Some(true))
}

/// What `spells.2da` says about a power with yes or no.
fn flag(content: &Content, power: PowerId, column: &str) -> bool {
    let table = content.table("spells");
    table.and_then(|table| table.int(power.0.into(), table.column(column))).is_some_and(|number| number > 0)
}

/// Works on the use of an item: the way there, the clip, the power and the end.
pub(super) fn work(ctx: &mut Ctx<'_>, who: ObjectId, usage: &mut Usage, begun: Time) -> Progress {
    let is_gone = usage.target.is_valid()
        && (!ctx.world.objects.contains(usage.target) || combat::is_out(ctx.world, usage.target));
    if combat::is_out(ctx.world, who) || is_gone {
        return Progress::Over;
    }
    let Some(mut cast) = cast(ctx, who, usage) else { return rest(ctx, who) };
    match usage.stage {
        Stage::New => {
            let is_hostile = flag(ctx.content, cast.power, "hostilesetting");
            if is_hostile {
                stealth::end(ctx.world, who);
            }
            // K1 lets others be the target only of what always harms, and everything else goes to the place (K1 0x005b6210).
            // K2 also lets them get medicine and know who throws something at them (K2 0x006d9500).
            let is_for_others = ctx.content.game() == Game::K2 && (!is_hostile || is_thrown(ctx, usage.item));
            if usage.target != who && !is_for_others && !flag(ctx.content, cast.power, "forcehostile") {
                (usage.target, cast.target) = (ObjectId::INVALID, ObjectId::INVALID);
            }
            usage.stage = Stage::There;
            if let Some(object) = ctx.world.objects.get_mut(who) {
                object.tasks.push_front(Task::Item(Order::Use(*usage)));
            }
            power::approach(ctx, who, &cast);
            Progress::Over
        }
        Stage::There => begin(ctx, who, usage, &cast),
        Stage::Begun | Stage::Done => go_on(ctx, who, usage, &cast, ctx.world.clock.now().since(begun)),
    }
}

fn begin(ctx: &mut Ctx<'_>, who: ObjectId, usage: &mut Usage, cast: &Cast) -> Progress {
    let Some(part) = item(ctx.world, usage.item) else { return Progress::Over };
    if part.properties.get(usage.property as usize).is_none_or(|property| is_used_up(part, property)) {
        tell(ctx.world, ctx.content, who, EMPTY, &[]);
        return rest(ctx, who);
    }
    let Some(manner) = manner(ctx, who, usage, cast) else { return Progress::Over };
    // The scripts of K2's medicine ask for this (K1 0x0050f170, K2 0x005b8000).
    if let Some(state) = combat::state_mut(&mut ctx.world.objects, who) {
        state.targets.powered = cast.target;
    }
    let is_thrown = is_thrown(ctx, usage.item);
    combat::begin_use(ctx, who, usage.target, manner.lasts as i32, is_thrown);
    if flag(ctx.content, cast.power, "hostilesetting") {
        combat::alarm(ctx, who, true);
    }
    usage.stage = Stage::Begun;
    play(ctx, who, usage, manner.clip, manner.by_target);
    Progress::Going
}

fn go_on(ctx: &mut Ctx<'_>, who: ObjectId, usage: &mut Usage, cast: &Cast, elapsed: u64) -> Progress {
    let Some(manner) = manner(ctx, who, usage, cast) else { return rest(ctx, who) };
    if usage.stage == Stage::Begun && elapsed >= manner.works_after.into() {
        usage.stage = Stage::Done;
        play(ctx, who, usage, manner.then, manner.by_target);
        combat::count_deed(ctx.world, who);
        // A grenade of K2 that is thrown by hand flies to a place, whoever stands there.
        let is_for_place = ctx.content.game() == Game::K2
            && kind_of(ctx, usage.item) == Some(kind::GRENADE)
            && cast.power.0 < FIRST_LAUNCHED;
        let target = if is_for_place { ObjectId::INVALID } else { cast.target };
        power::release(ctx, who, &Cast { target, ..*cast });
        spend(ctx.world, ctx.content, usage.item, usage.property as usize);
    }
    if elapsed >= manner.lasts.into() { rest(ctx, who) } else { Progress::Going }
}

/// K2: the powers from here on are those of a launcher.
const FIRST_LAUNCHED: u16 = 246;

fn play(ctx: &mut Ctx<'_>, who: ObjectId, usage: &Usage, clip: Animation, by_target: bool) {
    let actor = if by_target && usage.target.is_valid() { usage.target } else { who };
    animation::set(ctx.world, ctx.content, actor, clip, 1.0);
}

/// Somebody is done and stands about again.
fn rest(ctx: &mut Ctx<'_>, who: ObjectId) -> Progress {
    animation::set(ctx.world, ctx.content, who, Animation::PAUSE, 1.0);
    Progress::Over
}

fn kind_of(ctx: &Ctx<'_>, id: ObjectId) -> Option<u8> {
    base(ctx.content, item(ctx.world, id)?).map(|base| base.item_type)
}

fn is_thrown(ctx: &Ctx<'_>, id: ObjectId) -> bool {
    matches!(kind_of(ctx, id), Some(kind::GRENADE | kind::ROCKET))
}

/// How somebody uses an item. Only people have clips for most of it.
fn manner(ctx: &Ctx<'_>, who: ObjectId, usage: &Usage, cast: &Cast) -> Option<Manner> {
    /// From this distance on a grenade is thrown high, in metres.
    const HIGH: f32 = 10.0;
    let kind = kind_of(ctx, usage.item)?;
    let object = ctx.world.objects.get(who)?;
    let looks = ctx.content.looks().creature(object.creature()?.appearance);
    let is_person = looks.is_some_and(|look| look.kind.is_person());
    let is_k2 = ctx.content.game() == Game::K2;
    let person = |clip: Animation| if is_person { clip } else { Animation::READY };
    let once = |clip: Animation, works_after: u32, lasts: u32| Manner {
        clip,
        then: clip,
        works_after,
        lasts,
        by_target: false,
    };
    Some(match kind {
        kind::GRENADE | kind::ROCKET if kind == kind::GRENADE || is_k2 => {
            let distance = object.position().distance(usage.place);
            match (is_person, is_k2 && has_launcher(ctx, who)) {
                (false, _) => once(Animation::READY, 800, 1500),
                (true, true) => once(Animation::FIRE_LAUNCHER, 950, 1500),
                (true, false) if distance < HIGH => once(Animation::THROW_LOW, 700, 1500),
                (true, false) => once(Animation::THROW_HIGH, 800, 1500),
            }
        }
        kind::DROID_GEAR => {
            let millis = animation::millis(ctx.content, object, Animation::DROID_CAST);
            let works_after = if millis == 0 { 300 } else { millis.saturating_sub(50) };
            Manner { then: Animation::DROID_CAST_LOOP, ..once(Animation::DROID_CAST, works_after, 1500) }
        }
        kind::SHIELD => once(person(Animation::EQUIP), 600, 1000),
        kind::STIMULANT | kind::REPAIR_KIT | kind::MEDPAC => {
            let is_for_other = is_k2 && usage.target != who;
            let clip = if is_for_other { Animation::THROW_SABER_LOOP } else { Animation::INJECT };
            Manner { by_target: kind != kind::REPAIR_KIT, ..once(person(clip), 750, 1500) }
        }
        kind::SQUAD_MEDPAC => Manner { by_target: true, ..once(person(Animation::EQUIP), 750, 1500) },
        _ => once(Animation::CAST_LOOP, 1, ctx.content.rules()?.power(cast.power)?.catch_time + 1),
    })
}

/// A power of an item has worked once. Of an item for a single use one is gone, and one without charges vanishes
/// (K1 0x0055de20).
fn spend(world: &mut World, content: &Content, id: ObjectId, number: usize) {
    let now = world.clock.now();
    let kind = item(world, id).and_then(|part| base(content, part)).map(|base| base.item_type);
    if item_mut(world, id).is_some_and(|part| use_once(part, number, kind, now)) {
        area::destroy_later(world, id, 0);
    }
}

/// Whether nothing is left of an item after one of its powers was used.
fn use_once(item: &mut Item, number: usize, kind: Option<u8>, now: Time) -> bool {
    let Some(used) = item.properties.get_mut(number) else { return false };
    /// How many charges a power takes, by the row of `iprp_chargecost.2da`.
    fn need(cost: u16) -> u8 {
        (7 - cost) as u8
    }
    match used.what.cost_value {
        1 if item.count > 1 => item.count -= 1,
        1 => {
            used.ready = false;
            return true;
        }
        cost @ 2..=6 => {
            item.charges = item.charges.checked_sub(need(cost)).unwrap_or(item.charges);
            let is_charged = |property: &Property| {
                property.what.name == Property::POWER && matches!(property.what.cost_value, 2..=6)
            };
            for property in item.properties.iter_mut().filter(|property| is_charged(property)) {
                property.ready &= item.charges >= need(property.what.cost_value);
            }
            // The original looks at the last property, whichever was used.
            let last = item.properties.iter().rfind(|property| property.is_used());
            let is_last_ready = last.is_some_and(|property| property.ready);
            let is_medicine = matches!(kind, Some(kind::STIMULANT | kind::MEDPAC | kind::SQUAD_MEDPAC));
            let has_other = item.properties.iter().any(|property| is_charged(property) && property.ready);
            return !is_last_ready && (is_medicine || !has_other);
        }
        8..=12 => {
            let left = used.left_today.unwrap_or(0).saturating_sub(1);
            (used.left_today, used.ready) = (Some(left), left > 0);
        }
        14..=18 => (used.used, used.ready) = (Some(now), false),
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use ke_rules::RawProperty;

    /// An item with powers of these costs.
    fn with_powers(charges: u8, costs: &[u16]) -> Item {
        let power = |cost: &u16| Property {
            what: RawProperty { name: Property::POWER, cost_value: *cost, ..RawProperty::default() },
            parameter_table: 0,
            upgrade: None,
            part: None,
            ready: true,
            left_today: (*cost > 7).then_some(2),
            used: None,
        };
        Item { charges, max_charges: charges, properties: costs.iter().map(power).collect(), ..Item::default() }
    }

    fn use_it(item: &mut Item, number: usize) -> bool {
        use_once(item, number, None, Time::default())
    }

    #[test]
    fn one_of_a_stack_goes_and_then_the_last() {
        let mut item = Item { count: 2, ..with_powers(0, &[1]) };
        assert!(!use_it(&mut item, 0));
        assert_eq!(item.count, 1);
        assert!(use_it(&mut item, 0));
    }

    #[test]
    fn charges_last_until_no_power_has_enough() {
        // The first power takes five charges and the second one.
        let mut item = with_powers(7, &[2, 6]);
        assert!(!use_it(&mut item, 0));
        assert_eq!((item.charges, item.properties[0].ready, item.properties[1].ready), (2, false, true));
        assert!(!use_it(&mut item, 1));
        assert!(use_it(&mut item, 1), "nothing can be done with it any more");
    }

    #[test]
    fn what_works_by_the_day_or_always_stays() {
        let mut item = with_powers(0, &[9, 13]);
        let uses = [use_it(&mut item, 0), use_it(&mut item, 0), use_it(&mut item, 1)];
        assert_eq!((uses, item.properties[0].ready, item.properties[1].ready), ([false; 3], false, true));
    }
}
