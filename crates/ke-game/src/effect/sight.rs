//! What is to be seen of effects: pictures that run on somebody, beams, shields, and marks beside a portrait.
//!
//! The game says which row of `visualeffects.2da` runs on whom, since when and until when. What that looks like is the
//! renderer's business.

use ke_formats::{Game, ResRef};
use ke_frame::{
    EffectLook, EffectTarget, MemberMark, ObjectId, Place, Sound, SoundChange, SoundEvent, SoundGroup, SoundId,
    VisualEffect,
};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::EffectKind;
use ke_script::Effect;

use super::{
    Arrival, Fate, Kind, Lasting, MAGICAL, NATURE, add, int, is_debilitated, lasting, lasts, make, part_of, remove,
};
use crate::clock::Clock;
use crate::content::Content;
use crate::object::{Object, ObjectType};
use crate::script::Ctx;
use crate::world::World;

/// Something to be seen of an effect.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Sight {
    /// What the renderer gets.
    pub picture: VisualEffect,
    /// The effect that it goes with. 0 for a picture that belongs to none.
    effect: u64,
    /// Whether it has been heard, which it is when it begins.
    is_heard: bool,
    /// What is heard for as long as it lasts.
    hum: Option<ResRef>,
}

/// A picture that can be heard now, and where.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "SightHum")]
pub(super) struct Hum {
    /// The number of the picture.
    picture: u32,
    owner: ObjectId,
    place: Vec3,
}

/// The rows that are beams. They need somebody whom they come from (K1 0x004ca960).
const BEAMS: [i32; 16] =
    [2026, 2027, 2028, 2029, 2037, 2038, 2049, 2050, 2051, 2052, 2053, 2061, 2065, 2066, 4037, 6000];

/// Whether a row of `visualeffects.2da` is a beam.
pub(super) fn is_beam(row: i32) -> bool {
    BEAMS.contains(&row)
}

/// Shows a picture: once, or as long as the effect lasts (K1 0x004daa40).
///
/// A picture that misses its target is seen at the origin of the area: the original works out a place beside the target and
/// then gives back another one (K1 0x004cbc00).
pub(super) fn show(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect) -> Fate {
    /// How far from the player's character pictures are seen that show once, in metres.
    const REACH: f32 = 252.0;
    let world = &mut *ctx.world;
    let Some(object) = world.objects.get(target) else { return Fate::Gone };
    let (row, misses) = (int(effect, 0), int(effect, 2) == 1);
    let table = ctx.content.table("visualeffects");
    let is_brief = table.is_some_and(|table| {
        table.row(&row.to_string()).and_then(|row| table.text(row, table.column("Type_FD"))) == Some("F")
    });
    let shows_once = is_brief || misses || lasts(effect, Lasting::Instant);
    let source = if effect.objects[0].is_valid() { effect.objects[0] } else { effect.creator };
    let player = world.objects.get(world.party.player);
    let is_near = player.is_some_and(|player| player.position().distance(object.position()) <= REACH);
    if shows_once && (!is_near || is_beam(row) && !world.objects.contains(source)) {
        return Fate::Gone;
    }
    let on = if misses { EffectTarget::Place(Place::default()) } else { EffectTarget::Object(target) };
    if let Ok(row) = u16::try_from(row) {
        let picture = VisualEffect {
            id: 0,
            look: EffectLook::Row(row),
            on,
            source: world.objects.contains(source).then_some(source),
            source_node: int(effect, 1) as u8,
            since: 0,
            lasts: !shows_once,
        };
        world.show(picture, if shows_once { 0 } else { effect.id });
    }
    if shows_once { Fate::Gone } else { Fate::Stays }
}

/// Shows a picture at a place once. Which way the place faces doesn't matter (K1 0x00507e20).
pub(super) fn show_at(world: &mut World, row: i32, position: Vec3) {
    if let Ok(row) = u16::try_from(row) {
        flash(world, EffectLook::Row(row), EffectTarget::Place(Place { position, ..Place::default() }));
    }
}

impl World {
    /// Adds something to be seen from this step on.
    fn show(&mut self, picture: VisualEffect, effect: u64) {
        self.effects.sight_numbers += 1;
        let picture = VisualEffect { id: self.effects.sight_numbers, since: self.clock.step(), ..picture };
        self.effects.sights.push(Sight { picture, effect, is_heard: false, hum: None });
    }
}

/// Something to be seen that belongs to no effect of the rules.
fn loose(look: EffectLook, on: EffectTarget, lasts: bool) -> VisualEffect {
    VisualEffect { id: 0, look, on, source: None, source_node: 0, since: 0, lasts }
}

/// Shows something once that belongs to no effect of the rules.
pub(crate) fn flash(world: &mut World, look: EffectLook, on: EffectTarget) {
    world.show(loose(look, on, false), 0);
}

/// Shows something that belongs to no effect of the rules, until [`stop_showing`].
pub(crate) fn keep_showing(world: &mut World, look: EffectLook, on: EffectTarget) {
    stop_showing(world, &look, on);
    world.show(loose(look, on, true), 0);
}

/// Takes away what [`keep_showing`] shows.
pub(crate) fn stop_showing(world: &mut World, look: &EffectLook, on: EffectTarget) {
    let is_it = |Sight { picture, effect, .. }: &Sight| *effect == 0 && picture.look == *look && picture.on == on;
    world.effects.sights.retain(|sight| !is_it(sight));
}

impl super::Field {
    /// What the renderer has to show.
    pub(crate) fn pictures(&self) -> impl Iterator<Item = &VisualEffect> {
        self.sights.iter().map(|sight| &sight.picture)
    }
}

/// Lets the pictures be heard: once when they begin, and those that last until they end (K1 0x006a5fc0).
///
/// The tables also have a sound for the end, but the name of its column has a letter too many, so the original never finds it
/// (K1 0x006a6590, K2 0x00872300).
pub(crate) fn sound(ctx: &mut Ctx<'_>) {
    /// How high above the feet they are heard.
    const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    let World { effects, objects, area, .. } = &mut *ctx.world;
    let sounds = &mut ctx.output.sounds;
    let there = |on: EffectTarget| match on {
        EffectTarget::Object(id) | EffectTarget::Node(id, _) => Some((id, objects.get(id)?.position() + CHEST)),
        EffectTarget::Place(place) => Some((area.object, place.position + CHEST)),
    };
    let sound = |name, place| Sound {
        name,
        group: SoundGroup::Spell,
        place: Some(place),
        volume: 127,
        reach: None,
        variance: None,
    };
    for sight in effects.sights.iter_mut().filter(|sight| !sight.is_heard) {
        sight.is_heard = true;
        let (EffectLook::Row(row), Some((_, place))) = (&sight.picture.look, there(sight.picture.on)) else { continue };
        let Some(table) = ctx.content.table("visualeffects") else { continue };
        let Some(row) = table.row(&row.to_string()) else { continue };
        let name = |column| table.text(row, table.column(column)).and_then(ResRef::new);
        sounds.extend(name("SoundImpact").map(|name| SoundEvent::Play(sound(name, place))));
        let hum = name("SoundDuration");
        if sight.picture.lasts {
            sight.hum = hum;
        } else {
            sounds.extend(hum.map(|name| SoundEvent::Play(sound(name, place))));
        }
    }
    let sights = &effects.sights;
    effects.hums.retain(|hum| {
        let goes_on = sights.iter().any(|sight| sight.picture.id == hum.picture);
        if !goes_on {
            sounds.push(SoundEvent::Stop(hum.name()));
        }
        goes_on
    });
    for sight in sights.iter().filter(|sight| sight.hum.is_some()) {
        let (Some(name), Some((owner, place))) = (sight.hum, there(sight.picture.on)) else { continue };
        let picture = sight.picture.id;
        match effects.hums.iter_mut().find(|hum| hum.picture == picture) {
            Some(hum) if hum.place != place => {
                hum.place = place;
                sounds.push(SoundEvent::Change(hum.name(), SoundChange::Place(place)));
            }
            Some(_) => {}
            None => {
                let hum = Hum { picture, owner, place };
                effects.hums.push(hum);
                sounds.push(SoundEvent::Start(hum.name(), sound(name, place)));
            }
        }
    }
}

impl Hum {
    fn name(self) -> SoundId {
        /// The first of the numbers for sounds of an object that nothing else uses.
        const SLOTS: u32 = 0x1000;
        SoundId { owner: self.owner, slot: SLOTS + self.picture }
    }
}

impl super::Field {
    /// Everything that could be heard is quiet. What lasts begins to sound again.
    pub(crate) fn forget_sounds(&mut self) {
        self.hums.clear();
    }
}

/// How much of each picture stays in the next one while the leader runs with the Force: the more, the faster he goes
/// (K1 0x006a5920, K2 0x00879460).
pub(crate) fn blur(world: &World, content: &Content) -> Option<f32> {
    /// The programs in `visualeffects.2da` that do it.
    const PROGRAMS: [i32; 2] = [1601, 1602];
    const MOST: f32 = 0.75;
    let leader = world.party.leader();
    let table = content.table("visualeffects")?;
    let blurs = |picture: &VisualEffect| {
        let EffectLook::Row(row) = picture.look else { return false };
        let program = table.row(&row.to_string()).and_then(|row| table.int(row, table.column("progfx_duration")));
        picture.lasts
            && picture.on == EffectTarget::Object(leader)
            && program.is_some_and(|program| PROGRAMS.contains(&program))
    };
    if !world.effects.pictures().any(blurs) || is_debilitated(world, leader) {
        return None;
    }
    let appearance = world.objects.get(leader)?.creature()?.appearance;
    let fastest = content.bodies().body(appearance).drive.top_speed;
    Some(if fastest > 0.0 { (world.control.speed() / fastest).min(1.0) * MOST } else { 0.0 })
}

/// The picture of an effect goes with it (K1 0x004dadc0).
pub(super) fn hide(world: &mut World, target: ObjectId, effect: &Effect) {
    let is_it = |sight: &Sight| {
        sight.effect == effect.id
            && sight.picture.on == EffectTarget::Object(target)
            && matches!(sight.picture.look, EffectLook::Row(row) if i32::from(row) == int(effect, 0))
    };
    let sights = &mut world.effects.sights;
    if let Some(place) = sights.iter().rposition(is_it) {
        sights.remove(place);
    }
}

/// Takes away what has been seen: pictures that show once, after a second, and those on somebody who is gone.
pub(crate) fn fade(world: &mut World) {
    let (step, objects) = (world.clock.step(), &world.objects);
    world.effects.sights.retain(|Sight { picture, .. }| {
        let is_there = match picture.on {
            EffectTarget::Object(object) | EffectTarget::Node(object, _) => objects.contains(object),
            EffectTarget::Place(_) => true,
        };
        is_there && (picture.lasts || step - picture.since < Clock::STEPS_PER_SECOND)
    });
}

/// A beam runs from its source to the target. It is a picture like any other (K1 0x004db090, K2 0x0059f5a0).
pub(super) fn show_beam(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect, arrival: Arrival) -> Fate {
    let kind = ctx.world.objects.get(target).map(Object::object_type);
    let is_k2 = ctx.content.game() == Game::K2;
    let can_be_hit = match kind {
        Some(ObjectType::Creature | ObjectType::Door | ObjectType::Placeable) => true,
        Some(ObjectType::Trigger) => is_k2,
        _ => false,
    };
    if can_be_hit {
        let mut picture = part_of(effect, Kind::Visual, &effect.ints[..3]);
        picture.objects[0] = effect.objects[0];
        add(ctx, target, picture, arrival);
    }
    Fate::Stays
}

/// Raises a shield, a row of `forceshields.2da`. It takes the place of an older one (K1 0x004df540).
pub(super) fn raise_shield(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect) -> Fate {
    let Some(object) = ctx.world.objects.get(target) else { return Fate::Gone };
    let Some(appearance) = object.creature().map(|creature| creature.appearance) else { return Fate::Stays };
    let older = object.effects.of(Kind::ForceShield).next().map(|shield| shield.id);
    if let Some(name) = older {
        remove(ctx, target, name);
    }
    let Some((rules, table)) = ctx.content.rules().zip(ctx.content.table("forceshields")) else { return Fate::Stays };
    let Ok(row) = u16::try_from(int(effect, 0)) else { return Fate::Stays };
    let Some(EffectKind::DamageResistance { types, amount, left, weak_to, .. }) = rules.energy_shield(row) else {
        return Fate::Stays;
    };
    let cell = |column: &str| table.int(row.into(), table.column(column));
    // Some droids have shields of another size.
    let picture = ["01", "02", "03", "04"]
        .into_iter()
        .find(|number| cell(&format!("Appearance_{number}")) == Some(appearance))
        .map_or_else(|| cell("VisualEffectDef"), |number| cell(&format!("VisualEffect_{number}")));
    // K2 marks the resistance of a shield with one more number.
    let is_shield = ctx.content.game() == Game::K2;
    let resistance = [types.bits().into(), amount, left.unwrap_or(0), weak_to.bits().into(), is_shield.into()];
    let mut picture = part_of(effect, Kind::Visual, &[picture.unwrap_or(0)]);
    let mut resistance = part_of(effect, Kind::DamageResistance, &resistance);
    (picture.creator, resistance.creator) = (target, target);
    resistance.subtype = resistance.subtype & !NATURE | MAGICAL;
    add(ctx, target, picture, Arrival::New);
    add(ctx, target, resistance, Arrival::New);
    Fate::Stays
}

/// Shows a row of `visualeffects.2da` once.
pub(super) fn show_once(ctx: &mut Ctx<'_>, target: ObjectId, row: i32, source: ObjectId) {
    let mut picture = make(ctx.world, target, Kind::Visual, &[row]);
    picture.objects[0] = source;
    add(ctx, target, lasting(picture, Lasting::Instant), Arrival::New);
}

/// Somebody has resisted a power (K1 0x004ded00).
pub(super) fn show_resisted(ctx: &mut Ctx<'_>, target: ObjectId, effect: &Effect) -> Fate {
    show_once(ctx, target, 4037, effect.objects[0]);
    Fate::Gone
}

/// A power has failed (K1 0x004dede0).
pub(super) fn show_fizzle(ctx: &mut Ctx<'_>, target: ObjectId) -> Fate {
    show_once(ctx, target, 4036, ObjectId::INVALID);
    Fate::Gone
}

/// Shows blood of the color that a creature has (K1 0x004d9320).
pub(super) fn bleed(ctx: &mut Ctx<'_>, target: ObjectId) {
    let row = ctx.world.objects.get(target).and_then(Object::creature).map(|creature| creature.appearance);
    let color = ctx
        .content
        .table("appearance")
        .and_then(|table| table.text(usize::try_from(row?).ok()?, table.column("BLOODCOLR")));
    let picture = match color {
        Some("R") => 158,
        Some("G") => 159,
        Some("Y") => 160,
        _ => return,
    };
    show_once(ctx, target, picture, ObjectId::INVALID);
}

/// Something that counts as help or hindrance beside a portrait: a row of `effecticon.2da` with a picture and a rank, none
/// of which the games show. An effect that does something once has none (K1 0x004e4790).
pub(super) fn show_icon(ctx: &Ctx<'_>, target: ObjectId, effect: &Effect) -> Fate {
    let is_creature = ctx.world.objects.get(target).is_some_and(|object| object.creature().is_some());
    let is_kept = is_creature && !lasts(effect, Lasting::Instant) && has_icon(ctx.content, int(effect, 0));
    if is_kept { Fate::Stays } else { Fate::Gone }
}

/// Whether a row has a picture and a rank.
fn has_icon(content: &Content, row: i32) -> bool {
    let Some((table, row)) = content.table("effecticon").zip(usize::try_from(row).ok()) else { return false };
    table.text(row, table.column("IconResRef")).is_some() && table.int(row, table.column("Priority")).is_some()
}

/// The effects on a creature that have a picture, as rows of `effecticon.2da`: by rank, and then in the order in which they
/// came (K1 0x004e4790).
pub(crate) fn icons(object: &Object, content: &Content) -> Vec<u16> {
    let Some(table) = content.table("effecticon") else { return Vec::new() };
    let mut rows: Vec<(i32, usize)> = Vec::new();
    for effect in object.effects.of(Kind::Icon) {
        let Ok(row) = usize::try_from(int(effect, 0)) else { continue };
        let rank = table.int(row, table.column("Priority")).unwrap_or(0);
        if !rows.contains(&(rank, row)) {
            rows.push((rank, row));
        }
    }
    rows.sort_by_key(|(rank, _)| *rank);
    let has_picture = |row: &usize| table.text(*row, table.column("IconResRef")).is_some();
    rows.into_iter().map(|(_, row)| row).filter(has_picture).filter_map(|row| u16::try_from(row).ok()).collect()
}

/// What a portrait says about the effects on a creature: how many of them help and how many hinder. All with the same icon
/// are one (K1 0x004e4790).
pub(crate) fn mark(object: &Object, content: &Content) -> MemberMark {
    let mut rows: Vec<i32> = object.effects.of(Kind::Icon).map(|effect| int(effect, 0)).collect();
    rows.sort_unstable();
    rows.dedup();
    let table = content.table("effecticon");
    let is_good = |row: i32| table.and_then(|table| table.int(usize::try_from(row).ok()?, table.column("Good")));
    let (mut helping, mut hindering) = (0, 0);
    for good in rows.into_iter().filter_map(is_good) {
        *(if good != 0 { &mut helping } else { &mut hindering }) += 1;
    }
    MemberMark::Effects { helping, hindering }
}
