use ke_formats::ResRef;
use ke_frame::{
    EffectLook, EffectTarget, Footstep, Maker, ObjectId, Place, Role, Sound, SoundChange, SoundEvent, SoundGroup,
    SoundId,
};
use ke_math::Vec3;
use ke_rules::Slot;

use super::body::Body;
use super::{Animation, turn_to_face};
use crate::effect;
use crate::object::Object;
use crate::script::Ctx;

/// Something that is heard when a clip comes to it.
#[derive(Clone, Copy, Debug)]
enum Noise {
    /// A foot touches the ground.
    Step,
    /// The body hits it.
    Fall,
    /// A weapon cuts the air or meets another: the name of the sounds in `weaponsounds.2da`, and how many there are.
    Weapon(&'static str, i32),
}

impl Noise {
    /// What an event of a clip means for the ears (K1 0x0061ab40). Blows that land are the business of the fight.
    fn of(event: &str) -> Option<Self> {
        const ALL: [(&str, Noise); 7] = [
            ("snd_footstep", Noise::Step),
            ("snd_hitground", Noise::Fall),
            ("swingshort", Noise::Weapon("swingshort", 3)),
            ("swinglong", Noise::Weapon("swinglong", 3)),
            ("swingtwirl", Noise::Weapon("swingtwirl", 3)),
            ("clash", Noise::Weapon("clash", 2)),
            ("hitparry", Noise::Weapon("parry", 2)),
        ];
        ALL.into_iter().find(|(name, _)| name.eq_ignore_ascii_case(event)).map(|(_, noise)| noise)
    }
}

/// Lets everybody hear what the clips of a creature come to in this step.
pub(super) fn hear(ctx: &mut Ctx<'_>, id: ObjectId, step: u64) {
    roll(ctx, id);
    let Some(object) = ctx.world.objects.get(id).filter(|object| object.creature().is_some()) else { return };
    let mut plays = object.animation.plays().iter().filter(|play| play.has_events).peekable();
    if plays.peek().is_none() {
        return;
    }
    let Some(body) = Body::of(object, ctx.content) else { return };
    let noises = plays.flat_map(|play| {
        let events = body.events(play.clip).iter().filter(|event| play.passes(event.time, step));
        events.filter_map(|event| Noise::of(&event.name))
    });
    for noise in noises.collect::<Vec<_>>() {
        match noise {
            Noise::Step => set_foot(ctx, id),
            Noise::Fall => fall(ctx, id),
            Noise::Weapon(name, count) => whistle(ctx, id, name, count),
        }
    }
}

/// A sound at a place, a little louder or softer than others of its kind.
fn sound(name: ResRef, group: SoundGroup, place: Vec3) -> Sound {
    Sound { name, group, place: Some(place), volume: 127, reach: None, variance: None }
}

/// The surface of the floor at a place: a row of `surfacemat.2da`. 0 where there is no floor.
fn surface(ctx: &Ctx<'_>, place: Vec3) -> u32 {
    let floor = ctx.content.ground().and_then(|ground| ground.floor(place.truncate()));
    floor.map_or(0, |floor| floor.surface)
}

fn maker(ctx: &Ctx<'_>, object: &Object) -> Maker {
    let role = match object.id() {
        id if id == ctx.world.party.leader() => Role::Controlled,
        id if ctx.world.party.contains(id) => Role::Companion,
        _ => Role::Other,
    };
    let size = object.creature().map_or(0, |creature| ctx.content.bodies().body(creature.appearance).size);
    Maker { role, size }
}

/// What water does under a foot, and what dirt does (K1 0x00619e10).
fn stir_up(ctx: &mut Ctx<'_>, id: ObjectId, is_wet: bool) {
    /// How high the splash is above the floor, in metres. The original looks for the surface of the water in the picture,
    /// and takes this where it finds none.
    const WATER: f32 = 0.35;
    let Some(object) = ctx.world.objects.get(id) else { return };
    let facing = object.creature().and_then(|creature| creature.manner.stand.facing()).unwrap_or(object.orientation);
    let ahead = match (object.animation.now(), is_wet) {
        (Animation::WALK_BACK, true) => -0.5,
        (Animation::WALK_BACK, false) => -0.1,
        (Animation::WALK | Animation::RUN, true) => 0.5,
        (Animation::WALK | Animation::RUN, false) => 0.1,
        _ => 0.0,
    };
    let place = object.position() + facing * ahead;
    let random = &mut ctx.world.random.motions;
    let (name, place) = if is_wet {
        let aside = random.below(20) as f32 * 0.01 * if random.below(2) == 0 { -1.0 } else { 1.0 };
        ("fx_step_splash", place + Vec3::Z * WATER + facing.cross(Vec3::Z) * aside)
    } else {
        ("fx_step_dust", place)
    };
    if let Some(model) = ResRef::new(name) {
        let place = Place { position: place, turn: turn_to_face(facing) };
        effect::flash(ctx.world, EffectLook::Model(model), EffectTarget::Place(place));
    }
}

/// A foot touches the ground (K1 0x0061a2d0). Droids on wheels have none.
fn set_foot(ctx: &mut Ctx<'_>, id: ObjectId) {
    const DIRT: u32 = 1;
    /// Old wood creaks now and then under the player (K1 0x0060ded0).
    const WOOD: u32 = 5;
    /// Feet that touch nothing: those of what flies.
    const WINGS: [u16; 2] = [6, 7];
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let look = ctx.content.looks().creature(creature.appearance);
    let Some(look) = look.filter(|look| look.wheels.is_none()) else { return };
    let (place, maker) = (object.position(), maker(ctx, object));
    let surface = surface(ctx, place);
    let stealthy = creature.manner.sneaks;
    let step = Footstep { place, feet: look.feet, surface: surface as u16, maker, stealthy };
    ctx.output.sounds.push(SoundEvent::Footstep(step));
    if WINGS.contains(&look.feet) {
        return;
    }
    match surface {
        DIRT => stir_up(ctx, id, false),
        6 | 11..=13 => stir_up(ctx, id, true),
        _ => {}
    }
    let random = &mut ctx.world.random.motions;
    if surface == WOOD && maker.role == Role::Controlled && random.below(100) < 5 {
        let creak = ResRef::new(&format!("as_cv_florcreak{}", random.below(3) + 1));
        let creak = creak.map(|name| SoundEvent::Play(sound(name, SoundGroup::PlayerStep, place)));
        ctx.output.sounds.extend(creak);
    }
}

/// A body hits the ground (K1 0x0060b400).
fn fall(ctx: &mut Ctx<'_>, id: ObjectId) {
    let Some(object) = ctx.world.objects.get(id) else { return };
    let place = object.position();
    let column = match surface(ctx, place) {
        1 | 3 | 14 => "falldirt",
        4 | 5 | 9 | 15 => "fallhard",
        6 | 11..=13 => "fallwater",
        10 => "fallmetal",
        _ => return,
    };
    let look = object.creature().and_then(|creature| ctx.content.looks().creature(creature.appearance));
    let name = look.and_then(|look| {
        let table = ctx.content.table("appearancesndset")?;
        ResRef::new(table.text(usize::try_from(look.sounds?).ok()?, table.column(column))?)
    });
    ctx.output.sounds.extend(name.map(|name| SoundEvent::Play(sound(name, SoundGroup::Unmaskable, place))));
}

/// A weapon cuts the air (K1 0x0060dc50). What the right hand holds decides how that sounds, unless there is a lightsaber in
/// the left one.
fn whistle(ctx: &mut Ctx<'_>, id: ObjectId, name: &str, count: i32) {
    /// How high above the ground it is heard.
    const HEIGHT: f32 = 1.5;
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let held = |slot| ctx.world.objects.get(creature.goods.worn.get(slot)?)?.item().map(|item| item.base);
    let left = held(Slot::LeftWeapon).filter(|base| base.is_lightsaber());
    let base = left.or_else(|| held(Slot::RightWeapon));
    let row = base.and_then(|base| ctx.content.rules()?.base_item(base)).map_or(0, |base| base.sounds);
    let place = object.position() + Vec3::Z * HEIGHT;
    let number = ctx.world.random.motions.below(count);
    let Some(table) = ctx.content.table("weaponsounds") else { return };
    let row = usize::from(row);
    let Some(name) = table.text(row, table.column(&format!("{name}{number}"))).and_then(ResRef::new) else { return };
    let variance = table.float(row, table.column("pitchoffset"));
    ctx.output.sounds.push(SoundEvent::Play(Sound { variance, ..sound(name, SoundGroup::Combat, place) }));
}

/// Wheels are heard for as long as a droid rolls, and higher when it is fast (K1 0x00610840, 0x006107c0).
fn roll(ctx: &mut Ctx<'_>, id: ObjectId) {
    /// Which of the sounds of a creature this is.
    const WHEELS: u32 = 1;
    let Some(object) = ctx.world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let look = ctx.content.looks().creature(creature.appearance);
    let Some((name, faster)) = look.and_then(|look| look.wheels) else { return };
    let is_fast = match object.animation.now() {
        Animation::WALK | Animation::WALK_BACK | Animation::WALK_INJURED | Animation::SNEAK => Some(false),
        Animation::RUN | Animation::RUN_INJURED => Some(true),
        _ => None,
    };
    let (place, before, maker) = (object.position(), creature.manner.stand.rolls, maker(ctx, object));
    let wheels = SoundId { owner: id, slot: WHEELS };
    if is_fast.is_some() && before.is_none() {
        let group = match maker {
            Maker { role: Role::Controlled, .. } => SoundGroup::PlayerStep,
            Maker { size: 1..=3, .. } => SoundGroup::CreatureStep,
            _ => SoundGroup::LargeStep,
        };
        ctx.output.sounds.push(SoundEvent::Start(wheels, sound(name, group, place)));
    }
    match is_fast {
        Some(is_fast) => {
            if before != Some(is_fast) {
                let rate = if is_fast { 1.0 + faster } else { 1.0 };
                ctx.output.sounds.push(SoundEvent::Change(wheels, SoundChange::Rate(rate)));
            }
            ctx.output.sounds.push(SoundEvent::Change(wheels, SoundChange::Place(place)));
        }
        None if before.is_some() => ctx.output.sounds.push(SoundEvent::Stop(wheels)),
        None => return,
    }
    if let Some(creature) = ctx.world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.manner.stand.rolls = is_fast;
    }
}
