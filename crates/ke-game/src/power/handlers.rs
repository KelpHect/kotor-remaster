//! The script actions about powers.

use std::sync::Arc;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::{ClassId, FeatId, FlightPath, Form, Power, PowerId, PowerKind, force_resistance};
use ke_script::{Action, Event, Location, Talent};

use super::shape::Shape;
use super::talent::{self, Wish};
use super::{Cast, Casting, Heard, Means, Memory, Order, Stage, can_afford, caster_level, has_ability, order};
use crate::combat::{self, Assault};
use crate::content::Content;
use crate::effect::{self, Kind, int};
use crate::event::Signal;
use crate::item;
use crate::object::{Object, by_rules};
use crate::party::summary::{self, News};
use crate::script::{Ctx, Table};
use crate::task::Task;

/// K2: gives somebody another number of bonus Force points. The player hears of it when it is his (K2 0x0069a0c0, 0x0069a1f0).
fn set_bonus_force_points(ctx: &mut Ctx<'_>, id: ObjectId, change: impl FnOnce(i32) -> i32) {
    let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
    let before = creature.sheet.bonus_force_points;
    creature.sheet.bonus_force_points = change(before);
    let gain = creature.sheet.bonus_force_points.saturating_sub(before);
    if creature.membership.made_by_player && gain != 0 {
        summary::note(ctx.world, News::BonusForcePoints(gain));
    }
}

pub(crate) fn register(table: &mut Table) {
    // No script of the games asks for another level of the power or wants it to work at once, so these arguments change
    // nothing here.
    table.add(
        Action::ActionCastSpellAtObject,
        |ctx: &mut Ctx<'_>, power: i32, target: ObjectId, _: i32, cheat: bool, _: i32, path: i32, _: Option<i32>| {
            cast_at_object(ctx, power, target, path, if cheat { Terms::Nothing } else { Terms::Usual });
        },
    );
    table.add(
        Action::ActionCastSpellAtLocation,
        |ctx: &mut Ctx<'_>, power: i32, to: Arc<Location>, _: i32, cheat: bool, path: i32| {
            let terms = if cheat { Terms::Nothing } else { Terms::Usual };
            cast(ctx, power, ObjectId::INVALID, to.position, path, terms);
        },
    );
    table.add(Action::ActionCastFakeSpellAtObject, |ctx: &mut Ctx<'_>, power: i32, target: ObjectId, path: i32| {
        cast_at_object(ctx, power, target, path, Terms::Fake);
    });
    table.add(Action::ActionCastFakeSpellAtLocation, |ctx: &mut Ctx<'_>, power: i32, to: Arc<Location>, path: i32| {
        cast(ctx, power, ObjectId::INVALID, to.position, path, Terms::Fake);
    });
    table.add(Action::GetSpellId, |ctx: &mut Ctx<'_>| {
        let is_creature = creature(ctx, ctx.caller()).is_some();
        own(ctx).last.filter(|_| is_creature).map_or(-1, |cast| i32::from(cast.power.0))
    });
    table.add(Action::GetSpellTargetObject, |ctx: &mut Ctx<'_>| {
        own(ctx).last.map_or(ObjectId::INVALID, |cast| cast.target)
    });
    table.add(Action::GetSpellTargetLocation, |ctx: &mut Ctx<'_>| {
        let orientation = ctx.world.objects.get(ctx.caller()).map_or(Vec3::ZERO, |object| object.orientation);
        Location { position: own(ctx).last.map_or(Vec3::ZERO, |cast| cast.place), orientation }
    });
    table.add(Action::GetSpellCastItem, |ctx: &mut Ctx<'_>| own(ctx).last.map_or(ObjectId::INVALID, |cast| cast.item));
    // Nothing in these games alters a power that is cast.
    table.add(Action::GetMetaMagicFeat, |_: &mut Ctx<'_>| 0);
    table.add(Action::GetSpellSaveDC, get_spell_save_dc);
    table.add(Action::GetCasterLevel, |ctx: &mut Ctx<'_>, caster: ObjectId| {
        caster_level(ctx.world, ctx.content, caster)
    });
    table.add(Action::ResistForce, resist_force);
    table.add(Action::EventSpellCastAt, |_: &mut Ctx<'_>, caster: ObjectId, power: i32, is_harmful: bool| Event {
        kind: CAST_AT,
        ints: vec![power, is_harmful.into()],
        objects: vec![caster],
        ..Event::default()
    });
    table.add(Action::GetLastSpellCaster, |ctx: &mut Ctx<'_>| {
        heard(ctx).map_or(ObjectId::INVALID, |heard| heard.caster)
    });
    table.add(Action::GetLastSpell, |ctx: &mut Ctx<'_>| heard(ctx).map_or(-1, |heard| heard.power));
    table.add(Action::GetLastSpellHarmful, |ctx: &mut Ctx<'_>| heard(ctx).is_some_and(|heard| heard.is_harmful));
    // The power of the round before. Whether it worked is something that nothing in the games ever notes (K1 0x0053ab40).
    table.add(Action::GetLastForcePowerUsed, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let state = combat::state(&ctx.world.objects, creature);
        state.map_or(0, |state| state.last_deed.power.map_or(-1, |power| i32::from(power.0)))
    });
    table.add(
        Action::GetWasForcePowerSuccessful,
        |ctx: &mut Ctx<'_>, id: ObjectId| {
            if creature(ctx, id).is_some() { -1 } else { 0 }
        },
    );
    register_talents(table);
    register_k2(table);
    for (action, goes_on) in [(Action::GetFirstObjectInShape, false), (Action::GetNextObjectInShape, true)] {
        table.add(
            action,
            move |ctx: &mut Ctx<'_>, shape: i32, size: f32, to: Arc<Location>, _: i32, types: i32, from: Vec3| {
                object_in_shape(ctx, (shape, size), [to.position, from], types, goes_on)
            },
        );
    }
}

fn register_talents(table: &mut Table) {
    // Dead creatures have their feats, too (K1 0x00539170).
    table.add(Action::GetHasFeat, |ctx: &mut Ctx<'_>, feat: i32, creature: ObjectId| {
        let feat = u16::try_from(feat).ok().map(FeatId);
        feat.and_then(|feat| by_rules(ctx.world, ctx.content, creature, |it| it.has_feat(feat))).unwrap_or(false)
    });
    table.add(Action::GetCreatureHasTalent, |ctx: &mut Ctx<'_>, wanted: Arc<Talent>, creature: ObjectId| {
        talent::has(ctx.world, ctx.content, creature, wanted.kind, wanted.id)
    });
    // The third number would keep some talents out, but the original keeps those out in any case.
    table.add(Action::GetCreatureTalentRandom, |ctx: &mut Ctx<'_>, group: i32, creature: ObjectId, _: i32| {
        talent::choose(ctx, creature, &Wish { group, is_strongest: false, without: (-1, -1) })
    });
    table.add(
        Action::GetCreatureTalentBest,
        |ctx: &mut Ctx<'_>, group: i32, strength: i32, creature: ObjectId, _: i32, kind: i32, number: i32| {
            talent::choose(ctx, creature, &Wish { group, is_strongest: strength != -1, without: (kind, number) })
        },
    );
    table.add(Action::GetCategoryFromTalent, |ctx: &mut Ctx<'_>, of: Arc<Talent>| talent::category(ctx.content, &of));
    table.add(Action::ActionUseTalentOnObject, |ctx: &mut Ctx<'_>, talent: Arc<Talent>, target: ObjectId| {
        let place = creature(ctx, target).and_then(|_| ctx.world.objects.get(target)).map(Object::position);
        if let Some(place) = place {
            use_talent(ctx, &talent, target, place);
        }
    });
    table.add(Action::ActionUseTalentAtLocation, |ctx: &mut Ctx<'_>, talent: Arc<Talent>, to: Arc<Location>| {
        if talent.kind == talent::POWER {
            use_talent(ctx, &talent, ObjectId::INVALID, to.position);
        }
    });
}

/// What only the scripts of K2 ask and do.
fn register_k2(table: &mut Table) {
    table.k2(Action::GetSpellForcePointCost, |ctx: &mut Ctx<'_>| own(ctx).cost);
    table.k2(Action::GetSpellBaseForcePointCost, |ctx: &mut Ctx<'_>, power: i32| {
        row(ctx, power).map_or(0, |(_, power)| i32::from(power.cost))
    });
    table.k2(Action::GetSpellFormMask, |ctx: &mut Ctx<'_>, power: i32| {
        row(ctx, power).map_or(0, |(_, power)| power.forms as i32)
    });
    table.k2(Action::GetSpellAcquired, |ctx: &mut Ctx<'_>, power: i32, id: ObjectId| {
        let power = u16::try_from(power).ok().map(PowerId);
        creature(ctx, id).zip(power).is_some_and(|(creature, power)| creature.sheet.knows(power))
    });
    table.k2(Action::GrantSpell, |ctx: &mut Ctx<'_>, power: i32, id: ObjectId| {
        let Some((power, _)) = row(ctx, power) else { return };
        let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) else { return };
        // The original lets the player's character learn one only while its last class uses the Force.
        let is_player = creature.sheet.is_player();
        if let Some(entry) = creature.sheet.classes.last_mut()
            && !entry.powers.contains(&power)
            && (!is_player || uses_force(ctx.content, entry.class))
        {
            entry.powers.push(power);
        }
    });
    table.k2(Action::GrantFeat, |ctx: &mut Ctx<'_>, feat: i32, id: ObjectId| {
        let Some(feat) = u16::try_from(feat).ok().map(FeatId) else { return };
        if ctx.content.rules().is_none_or(|rules| rules.feat(feat).is_none()) {
            return;
        }
        effect::moving_points(ctx.world, ctx.content, id, |world| {
            if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
                creature.sheet.learn(feat);
            }
        });
    });
    table.k2(Action::GetBonusForcePoints, |ctx: &mut Ctx<'_>, id: ObjectId| {
        creature(ctx, id).map_or(0, |creature| creature.sheet.bonus_force_points)
    });
    table.k2(Action::SetBonusForcePoints, |ctx: &mut Ctx<'_>, id: ObjectId, points: i32| {
        set_bonus_force_points(ctx, id, |_| points);
    });
    table.k2(Action::AddBonusForcePoints, |ctx: &mut Ctx<'_>, id: ObjectId, points: i32| {
        set_bonus_force_points(ctx, id, |before| before.wrapping_add(points));
    });
    table.k2(Action::DisableHealthRegen, |ctx: &mut Ctx<'_>, is_off: bool| {
        ctx.world.effects.is_healing_off = is_off;
    });
    table.k2(Action::SetCurrentForm, |ctx: &mut Ctx<'_>, id: ObjectId, form: i32| {
        let Some(form) = u16::try_from(form).ok().map(PowerId) else { return };
        let knows = creature(ctx, id).is_some_and(|creature| creature.sheet.knows(form));
        if knows && let Some(object) = ctx.world.objects.get_mut(id) {
            object.powers.form = Some(form);
        }
    });
    table.k2(Action::IsFormActive, |ctx: &mut Ctx<'_>, id: ObjectId, form: i32| {
        let taken = ctx.world.objects.get(id).and_then(|object| object.powers.form);
        let is_it = taken.is_some_and(|taken| i32::from(taken.0) == form);
        let is_idle = taken
            .and_then(Form::from_power)
            .is_some_and(|form| by_rules(ctx.world, ctx.content, id, |it| it.active_form()).flatten() != Some(form));
        is_it && !is_idle
    });
    // It asks for total defence instead, which nothing in the game orders (K2 0x0068bd70).
    table.k2(Action::IsMeditating, |_: &mut Ctx<'_>, _: ObjectId| false);
}

/// A row of `spells.2da` by the number that a script has for it.
fn row<'a>(ctx: &Ctx<'a>, number: i32) -> Option<(PowerId, &'a Power)> {
    let power = PowerId(u16::try_from(number).ok()?);
    Some((power, ctx.content.rules()?.power(power)?))
}

fn uses_force(content: &Content, class: ClassId) -> bool {
    content.rules().and_then(|rules| rules.class(class)).is_some_and(|class| class.uses_force)
}

/// Lets the object that runs the script do what it has chosen (K1 0x00500ca0, 0x004fd070).
fn use_talent(ctx: &mut Ctx<'_>, talent: &Talent, target: ObjectId, place: Vec3) {
    let (id, Ok(number)) = (ctx.caller(), u16::try_from(talent.id)) else { return };
    let takes_orders =
        ctx.world.objects.get(id).is_some_and(|object| object.commandable && object.creature().is_some());
    if !takes_orders {
        return;
    }
    match talent.kind {
        talent::POWER => {
            let power = PowerId(number);
            // Whoever has an item for it takes that, although he could do it himself.
            let chosen = Some((talent.item, talent.item_property)).filter(|(item, _)| item.is_valid());
            let tool = chosen.or_else(|| talent::find_item(ctx.world, ctx.content, id, power));
            if let Some((item, property)) = tool {
                item::order_use(ctx, id, item, property as u32, target, place);
                return;
            }
            let what = Cast { power, target, place, item: ObjectId::INVALID };
            let means = match talent.multi_class {
                talent::OWN_ABILITY => Means::Ability,
                talent::NO_CLASS => Means::Free,
                class => Means::Force(class),
            };
            order(ctx, id, Casting { what, means, path: None, is_fake: false });
        }
        talent::FEAT => combat::order_attack(ctx, id, Assault { feat: Some(FeatId(number)), ..Assault::on(target) }),
        _ => {}
    }
}

/// The first object in a shape, or the next one after the last that was found, whoever asked for that (K1 0x0054a260).
fn object_in_shape(
    ctx: &mut Ctx<'_>,
    (shape, size): (i32, f32),
    [to, from]: [Vec3; 2],
    types: i32,
    goes_on: bool,
) -> ObjectId {
    let caller = ctx.world.objects.get(ctx.caller()).map(Object::position);
    let start = goes_on.then(|| ctx.world.effects.shape_cursor as usize + 1);
    let Some((at, id)) = Shape::new(shape, size, to, from, caller).next(ctx.world, types, start) else {
        return ObjectId::INVALID;
    };
    ctx.world.effects.shape_cursor = at as u32;
    id
}

fn creature<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a crate::object::Creature> {
    ctx.world.objects.get(id).and_then(Object::creature)
}

/// What the object that runs the script remembers of powers.
fn own(ctx: &Ctx<'_>) -> Memory {
    ctx.world.objects.get(ctx.caller()).map(|object| object.powers.clone()).unwrap_or_default()
}

fn heard(ctx: &Ctx<'_>) -> Option<Heard> {
    ctx.world.objects.get(ctx.caller())?.powers.heard
}

/// How a script wants a power to be cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terms {
    /// The caster has to be able to, and pays.
    Usual,
    /// It costs nothing.
    Nothing,
    /// It is only for show.
    Fake,
}

fn cast_at_object(ctx: &mut Ctx<'_>, power: i32, target: ObjectId, path: i32, terms: Terms) {
    if let Some(place) = ctx.world.objects.get(target).map(Object::position) {
        cast(ctx, power, target, place, path, terms);
    }
}

/// Lets the object that runs the script cast a power, when it takes orders (K1 0x0052ee50).
fn cast(ctx: &mut Ctx<'_>, power: i32, target: ObjectId, place: Vec3, path: i32, terms: Terms) {
    let id = ctx.caller();
    let Some(path) = FlightPath::from_script(path) else { return };
    let Some(power) = u16::try_from(power).ok().map(PowerId) else { return };
    let Some(object) = ctx.world.objects.get(id) else { return };
    let what = Cast { power, target, place, item: ObjectId::INVALID };
    let casting = Casting { what, means: Means::Free, path, is_fake: terms == Terms::Fake };
    if object.creature().is_none() {
        let casts = object.placeable().is_some() && (object.commandable || casting.is_fake);
        if casts && let Some(object) = ctx.world.objects.get_mut(id) {
            object.tasks.push(Task::Power(Order::Cast(casting, Stage::default())));
        }
        return;
    }
    let means = match terms {
        Terms::Usual if !object.commandable => return,
        Terms::Usual => usual_means(ctx, id, power),
        Terms::Nothing => object.commandable.then_some(Means::Free),
        Terms::Fake => Some(Means::Force(0)),
    };
    if let Some(means) = means {
        order(ctx, id, Casting { means, ..casting });
    }
}

/// How a creature casts a power by itself: as a member of its first Force class, when it has the points, or else as an
/// ability of its own. Whether it has learned the power doesn't matter.
pub(super) fn usual_means(ctx: &Ctx<'_>, id: ObjectId, power: PowerId) -> Option<Means> {
    let rules = ctx.content.rules()?;
    let classes = &creature(ctx, id)?.sheet.classes;
    let is_learned_by = |place: &usize| {
        let class = classes[*place].class;
        uses_force(ctx.content, class) && rules.power(power).is_some_and(|power| power.min_level(class).is_some())
    };
    let class = (0..classes.len()).find(is_learned_by).filter(|_| can_afford(ctx.world, ctx.content, id, power));
    let by_class = class.map(|place| Means::Force(place as u8));
    by_class.or_else(|| has_ability(ctx.world, id, power).then_some(Means::Ability))
}

/// How hard it is to withstand what the caller casts. Without a caster it is 14 (K1 0x0053d320).
fn get_spell_save_dc(ctx: &mut Ctx<'_>) -> i32 {
    const USUAL: i32 = 14;
    let power = own(ctx).last.map(|cast| cast.power);
    by_rules(ctx.world, ctx.content, ctx.caller(), |it| it.power_difficulty(power)).unwrap_or(USUAL)
}

/// Whether the target keeps a power of the source from working on it (K1 0x00541cc0, K2 0x00690980): 2 when it is immune, 1
/// when it resists with the dice, 0 when it doesn't, and -1 for what can't be resisted.
fn resist_force(ctx: &mut Ctx<'_>, source: ObjectId, target: ObjectId) -> i32 {
    let Some(cast) = ctx.world.objects.get(source).and_then(|source| source.powers.last) else { return 0 };
    let Some(power) = ctx.content.rules().and_then(|rules| rules.power(cast.power)) else { return 0 };
    let Some(object) = ctx.world.objects.get(target).filter(|target| target.creature().is_some()) else { return 0 };
    let number = i32::from(cast.power.0);
    if object.effects.of(Kind::PowerImmunity).any(|effect| [number, -1].contains(&int(effect, 0))) {
        return 2;
    }
    if power.kind != PowerKind::Force {
        let is_k2_ability = ctx.content.game() == Game::K2 && power.kind == PowerKind::Special;
        return if is_k2_ability { 0 } else { -1 };
    }
    let resistance = by_rules(ctx.world, ctx.content, target, |it| force_resistance(it.effects)).unwrap_or(0);
    if resistance <= 0 {
        return 0;
    }
    let roll = 1 + ctx.world.random.effects.draw() % 20;
    (roll + strength(ctx, source, power.innate_level) < resistance).into()
}

/// The level that counts against resistance.
fn strength(ctx: &Ctx<'_>, source: ObjectId, innate_level: u8) -> i32 {
    let level = by_rules(ctx.world, ctx.content, source, |it| it.level());
    let memory = ctx.world.objects.get(source).map(|object| &object.powers);
    match memory.map(|memory| (memory.is_by_item, memory.means)) {
        Some((true, _)) => super::item_level(ctx.world, source),
        Some((false, Means::Force(_))) if level.is_some() => level.unwrap_or(0),
        _ => 2 * i32::from(innate_level) - 1,
    }
}

/// The number of this event among the kinds of events (K1 0x004af630).
pub(crate) const CAST_AT: u16 = 2;

/// What an object hears of the event that `EventSpellCastAt` has made.
pub(crate) fn signal(event: &Event) -> Option<Signal> {
    let [power, is_harmful, ..] = event.ints[..] else { return None };
    let caster = event.objects.first().copied().unwrap_or_default();
    Some(Signal::CastAt { caster, power, is_harmful: is_harmful != 0 })
}
