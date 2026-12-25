//! What the display offers of powers, and what comes of it when the player chooses one.

use ke_formats::{Game, ResRef};
use ke_frame::{ActionView, Hindrance, ObjectId, PlayerAction, Words};
use ke_math::Vec3;
use ke_rules::{Creature, Excluded, FeatId, Power, PowerId, Purpose, Race};

use super::{Cast, Casting, Means, can_afford, order};
use crate::animation;
use crate::combat::{self, Forbidden};
use crate::content::Content;
use crate::globals::Global;
use crate::item::{self, Item, Property};
use crate::object::{self, Object, by_rules};
use crate::script::Ctx;
use crate::task::{self, Task};
use crate::world::World;

/// K2: the forms, which have a slot of their own and cost nothing.
const FORMS: std::ops::RangeInclusive<u16> = 258..=268;

/// K2: the feats that let somebody get furious, the best first, and the powers that do it (0x00779e00).
const FURY: [(FeatId, PowerId); 3] =
    [(FeatId(233), PowerId(273)), (FeatId(232), PowerId(272)), (FeatId(231), PowerId(271))];

/// K2: the feats that let somebody confuse droids, the best first, and their powers (0x0077a030).
const DROID_TRICKS: [(FeatId, PowerId); 2] = [(FeatId(235), CONFUSE_DROID), (FeatId(234), PowerId(201))];
const CONFUSE_DROID: PowerId = PowerId(269);

/// The powers that the leader can use on itself, for its first slot: of each chain the best it knows (K1 0x00616230,
/// K2 0x00779510).
pub(crate) fn own(world: &World, content: &Content) -> Vec<ActionView> {
    let id = world.party.leader();
    let mut offers = Vec::new();
    if content.game() == Game::K2 {
        offers.extend(implants(world, id));
        offers.extend(by_feat(world, content, id, &FURY));
    }
    offers.extend(learned(world, content, id, Purpose::Helping, None));
    offers
}

/// K2: the forms that the leader can take on (0x0077aeb0).
pub(crate) fn forms(world: &World, content: &Content) -> Vec<ActionView> {
    let id = world.party.leader();
    let Some((creature, rules)) = world.objects.get(id).and_then(Object::creature).zip(content.rules()) else {
        return Vec::new();
    };
    if world.area.restricted {
        return Vec::new();
    }
    let known = creature.sheet.classes.iter().flat_map(|class| class.powers.iter().copied());
    let forms = rules.strongest_powers(known.filter(|power| FORMS.contains(&power.0)), Purpose::Helping);
    forms.into_iter().filter_map(|form| Some(offer(form, rules.power(form)?, None))).collect()
}

/// The powers with which the leader can harm somebody, for the second slot of the target. Those that are no use against one
/// of his kind are left out. Droids have none of their own, but some of what they wear works like one (K1 0x006191f0, K2
/// 0x0077a4f0).
pub(crate) fn hostile(world: &World, content: &Content, target: ObjectId) -> Vec<ActionView> {
    let id = world.party.leader();
    let Some(leader) = world.objects.get(id).and_then(Object::creature) else { return Vec::new() };
    if world.area.restricted {
        return Vec::new();
    }
    let kind = kind(world, target);
    if leader.sheet.race == Race::DROID {
        return worn(world, content, id, kind);
    }
    let mut offers = Vec::new();
    if content.game() == Game::K2 && kind == Some(Excluded::Droid) {
        let tricks = if is_confused(world, CONFUSE_DROID) { &DROID_TRICKS[1..] } else { &DROID_TRICKS };
        offers.extend(by_feat(world, content, id, tricks));
    }
    offers.extend(learned(world, content, id, Purpose::Harming, Some(target)));
    offers
}

/// What a target is, as far as powers make a difference.
fn kind(world: &World, target: ObjectId) -> Option<Excluded> {
    let Some(creature) = world.objects.get(target).and_then(Object::creature) else { return Some(Excluded::Thing) };
    match creature.sheet.race {
        Race::DROID => Some(Excluded::Droid),
        Race::HUMAN => Some(Excluded::Human),
        _ => None,
    }
}

fn is_of_use(power: &Power, against: Option<Excluded>) -> bool {
    against.is_none_or(|kind| power.excluded & kind as u32 == 0)
}

/// The best powers with this purpose that somebody has learned. K1 goes through his classes one by one, K2 through all of
/// them at once (K1 0x0064af10, K2 0x008495c0).
fn learned(
    world: &World,
    content: &Content,
    id: ObjectId,
    purpose: Purpose,
    target: Option<ObjectId>,
) -> Vec<ActionView> {
    let Some((object, rules)) = world.objects.get(id).zip(content.rules()) else { return Vec::new() };
    let Some(creature) = object.creature().filter(|_| !world.area.restricted) else { return Vec::new() };
    let is_offered = |id: &PowerId| {
        let is_of_use = |power| is_of_use(power, target.and_then(|target| kind(world, target)));
        rules.power(*id).is_some_and(is_of_use) && is_shown(world, content, creature, *id, target)
    };
    let classes = creature.sheet.classes.iter().map(|class| class.powers.iter().copied().filter(is_offered));
    let powers = match content.game() {
        Game::K1 => classes.flat_map(|known| rules.strongest_powers(known, purpose)).collect(),
        Game::K2 => rules.strongest_powers(classes.flatten(), purpose),
    };
    // The original takes the caster to be a centimetre away from himself.
    let target = target.and_then(|target| world.objects.get(target));
    let distance = target.map_or(0.01, |target| target.position().distance(object.position()));
    let points = [creature.all_force_points(), object.all_hit_points()];
    let offers = by_rules(world, content, id, |it| {
        let offers = powers.iter().filter_map(|id| Some((*id, rules.power(*id)?)));
        offers.map(|(id, power)| offer(id, power, hindrance(it, power, points, distance))).collect()
    });
    offers.unwrap_or_default()
}

/// Whether K2 shows a power that somebody knows. Some are only for the dark or the light, two confuse people and two others
/// beasts, and nobody confuses two at once (0x008495c0).
fn is_shown(
    world: &World,
    content: &Content,
    creature: &object::Creature,
    power: PowerId,
    target: Option<ObjectId>,
) -> bool {
    const BEAST: u8 = 2;
    if content.game() == Game::K1 {
        return true;
    }
    let target = target.and_then(|target| world.objects.get(target)).and_then(Object::creature);
    let is_beast = target.is_some_and(|it| it.sheet.race == Race::HUMAN && it.sheet.subrace == BEAST);
    let alignment = creature.sheet.alignment.value();
    let fits = match power.0 {
        181 | 200 => !is_beast,
        182 | 184 => is_beast,
        144..=149 => alignment <= 40,
        167..=172 => alignment >= 60,
        _ => !FORMS.contains(&power.0),
    };
    fits && !is_confused(world, power)
}

/// Whether somebody is confused by this power already. One at a time is all.
fn is_confused(world: &World, power: PowerId) -> bool {
    let name = match power.0 {
        200 => "000_Human_Conf_Active",
        184 => "000_Beast_Conf_Active",
        269 => "000_Droid_Conf_Active",
        _ => return false,
    };
    matches!(world.globals.get(name), Some(Global::Number(1..)))
}

/// Why somebody can't use a power now. The reasons that come later count more (K1 0x0064a870).
fn hindrance(it: &Creature<'_>, power: &Power, points: [i32; 2], distance: f32) -> Option<Hindrance> {
    let [force_points, hit_points] = points;
    if it.wears_forbidden(power) {
        Some(Hindrance::Armor)
    } else if distance * distance <= power.min_range * power.min_range {
        Some(Hindrance::TooClose)
    } else if !it.can_pay(power, force_points, i32::MAX) {
        Some(Hindrance::NoForcePoints)
    } else if !it.can_pay(power, force_points, hit_points) {
        // K2 has no words for it.
        Some(Hindrance::Unnamed)
    } else {
        (!it.wears_required(power)).then_some(Hindrance::MissingItem)
    }
}

fn offer(id: PowerId, power: &Power, hindrance: Option<Hindrance>) -> ActionView {
    let (action, name) = (PlayerAction::Power(id.0), Words::Number(power.name));
    ActionView { action, name, icon: power.icon, count: 1, hindrance }
}

/// K2: what the best of these feats lets somebody do. It has the name and the picture of the feat, and costs nothing.
fn by_feat(world: &World, content: &Content, id: ObjectId, feats: &[(FeatId, PowerId)]) -> Option<ActionView> {
    let has = |feat| by_rules(world, content, id, |it| it.has_feat(feat)) == Some(true);
    let (feat, power) = feats.iter().find(|(feat, _)| has(*feat))?;
    let feat = content.rules()?.feat(*feat)?;
    let action = PlayerAction::Power(power.0);
    Some(ActionView { action, name: Words::Number(feat.name), icon: feat.icon, count: 1, hindrance: None })
}

/// What a droid wears that harms others: of each line the best (K1 0x00618c20, K2 0x00778ba0).
fn worn(world: &World, content: &Content, id: ObjectId, against: Option<Excluded>) -> Vec<ActionView> {
    let creature = world.objects.get(id).and_then(Object::creature);
    let Some((creature, rules)) = creature.zip(content.rules()) else { return Vec::new() };
    let items: Vec<_> =
        creature.goods.worn.iter().filter_map(|(_, id)| Some((id, world.objects.get(id)?.item()?))).collect();
    let power_of = |item: &Item| {
        let property = item.properties.iter().find(|property| property.what.name == Property::POWER)?;
        Some((PowerId(property.what.subtype), *property))
    };
    let powers = items.iter().filter_map(|(_, item)| power_of(item)).map(|(power, _)| power);
    let powers = powers.filter(|power| rules.power(*power).is_some_and(|power| is_of_use(power, against)));
    let offers = rules.strongest_powers(powers, Purpose::Harming).into_iter().filter_map(|wanted| {
        let (id, item, property) = items.iter().find_map(|(id, item)| {
            let (power, property) = power_of(item)?;
            (power == wanted).then_some((*id, *item, property))
        })?;
        let power = rules.power(wanted)?;
        let hindrance = by_rules(world, content, world.party.leader(), |it| {
            if !it.wears_required(power) {
                Some(Hindrance::MissingItem)
            } else if it.wears_forbidden(power) {
                Some(Hindrance::Armor)
            } else {
                item::is_used_up(item, &property).then_some(Hindrance::NoForcePoints)
            }
        })?;
        let icon = if power.icon.is_empty() { item::icon(content, item)? } else { power.icon };
        let (action, name) = (PlayerAction::Item(id), Words::Number(power.name));
        Some(ActionView { action, name, icon, count: 1, hindrance })
    });
    offers.collect()
}

/// K2: the number of what the leader's implant does now.
const IMPLANT_NOW: &str = "CANDEROUS_CUR_IMPLANT";

/// K2: what the leader's implant does now, for Mandalore (0x0074da40).
pub(crate) fn implant(world: &World) -> Option<PlayerAction> {
    let Some(Global::Number(now @ 1..=4)) = world.globals.get(IMPLANT_NOW) else { return None };
    let is_his = !implants(world, world.party.leader()).is_empty();
    is_his.then_some(PlayerAction::Implant(now.unsigned_abs()))
}

/// K2: the four things that Mandalore's implant can do. The names of the two pictures are swapped in the original as well
/// (0x00779850).
fn implants(world: &World, id: ObjectId) -> Vec<ActionView> {
    const OFFERS: [(u8, u32, &str); 4] = [
        (1, 48429, "ii_implant1_001"),
        (2, 48430, "ii_implant3_003"),
        (4, 48431, "ii_implant2_002"),
        (3, 48432, "ii_implant3_004"),
    ];
    const IMPLANT_SWITCHING: FeatId = FeatId(203);
    let creature = world.objects.get(id).and_then(Object::creature);
    if !creature.is_some_and(|creature| creature.sheet.feats.contains(&IMPLANT_SWITCHING)) {
        return Vec::new();
    }
    let offer = |(number, name, icon): (u8, u32, &str)| {
        let (action, name) = (PlayerAction::Implant(number), Words::Number(name));
        Some(ActionView { action, name, icon: ResRef::new(icon)?, count: 1, hindrance: None })
    };
    OFFERS.into_iter().filter_map(offer).collect()
}

/// K2: Mandalore lets his implant do something else. A script gives him the effects (0x0077a280).
pub(crate) fn switch_implant(ctx: &mut Ctx<'_>, number: u8) {
    let globals = &mut ctx.world.globals;
    if let Some(before) = globals.get(IMPLANT_NOW).cloned() {
        globals.set("CANDEROUS_P_IMPLANT", before);
    }
    globals.set(IMPLANT_NOW, Global::Number(number as i8));
    let script = ResRef::new("a_swapimplant").unwrap_or_default();
    ctx.run(script, ctx.world.party.leader());
}

/// The leader casts a power because the player wants it, in its turn when it fights (K1 0x0060f330, 0x005254c0, K2
/// 0x007791a0).
pub(crate) fn command(ctx: &mut Ctx<'_>, power: PowerId, target: ObjectId) {
    let id = ctx.world.party.leader();
    let Some((object, rules)) = ctx.world.objects.get(id).zip(ctx.content.rules()) else { return };
    let (Some(creature), Some(rule)) = (object.creature(), rules.power(power)) else { return };
    let is_k2 = ctx.content.game() == Game::K2;
    if is_k2 && FORMS.contains(&power.0) {
        // It costs nothing, not even time (K2 0x0077d120).
        if creature.sheet.knows(power)
            && let Some(object) = ctx.world.objects.get_mut(id)
        {
            object.powers.form = Some(power);
        }
        return;
    }
    let is_by_feat = |(feat, by_feat): &(FeatId, PowerId)| *by_feat == power && creature.sheet.feats.contains(feat);
    let means = if is_k2 && FURY.iter().chain(&DROID_TRICKS).any(is_by_feat) {
        Means::Free
    } else {
        let uses_force = |class| rules.class(class).is_some_and(|class| class.uses_force);
        let Some(place) = creature.sheet.classes.iter().position(|class| uses_force(class.class)) else { return };
        if !creature.sheet.knows(power) || !can_afford(ctx.world, ctx.content, id, power) {
            return;
        }
        Means::Force(place as u8)
    };
    if rule.is_harmful() {
        animation::set_ready(ctx.world, ctx.content, id, true);
    }
    if is_free(ctx.world, id) {
        task::clear(ctx.world, id);
    }
    combat::check(ctx.world, id, [Forbidden::Power]);
    let what = Cast { power, target, place: Vec3::ZERO, item: ObjectId::INVALID };
    order(ctx, id, Casting { what, means, path: None, is_fake: false });
}

/// Whether the leader drops what it is busy with for a power or for other weapons: when it doesn't fight, unless that is a deed of the same sort
/// (K1 0x004f8770, 0x004ebb70).
pub(crate) fn is_free(world: &World, id: ObjectId) -> bool {
    let is_deed = |task: &Task| matches!(task, Task::Power(_) | Task::Item(_) | Task::Combat(_));
    let is_involved = combat::state(&world.objects, id).and_then(|state| state.alert).is_some_and(|it| it.is_involved);
    !is_involved && !world.objects.get(id).is_some_and(|object| object.tasks.waiting().any(is_deed))
}
