use ke_formats::{ResRef, Rgb};
use ke_frame::{AreaSettings, Flash, Fog, ObjectId, Precipitation, Sound, SoundEvent, SoundGroup, Weather};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Action;

use super::{header, room, sound};
use crate::area::Module;
use crate::clock::{Clock, Time};
use crate::content::Content;
use crate::module::Stage;
use crate::object::Object;
use crate::script::{Ctx, Table};
use crate::world::World;

/// A part of the day. Dawn and dusk last an hour each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(name = "PhaseOfDay")]
pub enum Phase {
    /// The sun is up.
    #[default]
    Day,
    /// It is dark.
    Night,
    /// The night ends.
    Dawn,
    /// The day ends.
    Dusk,
}

impl Phase {
    /// The phase at an hour. The module says in which hours dawn and dusk begin (K1 0x004c6210).
    pub fn at(hour: u8, dawn: u8, dusk: u8) -> Self {
        let is_light = if dawn < dusk { (dawn..=dusk).contains(&hour) } else { hour < dusk || hour > dawn };
        match hour {
            _ if dawn == dusk => Self::Day,
            _ if hour == dawn => Self::Dawn,
            _ if hour == dusk => Self::Dusk,
            _ if is_light => Self::Day,
            _ => Self::Night,
        }
    }

    /// Whether music and sounds are those of the night: from dusk to dawn (K1 0x0068d690).
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Night | Self::Dusk)
    }
}

/// The time of day when the module last looked at the clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Daytime {
    /// The part of the day.
    pub phase: Phase,
    /// The hour, from 0 to 23.
    pub hour: u8,
}

impl Daytime {
    /// The time of day now in a module.
    pub(crate) fn now(clock: &Clock, module: &Module) -> Self {
        let hour = clock.time_of_day().hour as u8;
        Self { phase: Phase::at(hour, module.dawn, module.dusk), hour }
    }
}

/// What scripts and chance make of the sky over an area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Sky {
    /// The colour of the fog, if a script has changed it: red, green and blue from 0 to 1.
    pub fog_color: Option<Vec3>,
    /// What falls from it, or has done so last.
    pub fallen: Option<Precipitation>,
    /// Whether it still falls.
    pub is_falling: bool,
    /// When it began or ended.
    pub since: Time,
    /// When that is decided again. The first time is as soon as the area has its turn.
    pub next: Time,
    /// The last flash of lightning.
    pub flash: Option<Flash>,
    /// When it may thunder again.
    pub next_thunder: Time,
}

/// Looks at the clock, once in every second step (K1 0x004c6210).
pub(crate) fn pass_time(ctx: &mut Ctx<'_>) {
    let daytime = Daytime::now(&ctx.world.clock, &ctx.world.module);
    if daytime == ctx.world.module.daytime {
        return;
    }
    ctx.world.module.daytime = daytime;
    if ctx.world.module.stage != Stage::Opening {
        ctx.output.sounds.push(SoundEvent::TimeOfDay(sound::time(ctx.world)));
    }
}

/// Decides every five minutes whether it rains or snows, by the chances that the area gives. It never does indoors
/// (K1 0x00508a30). No area of K1 has a chance of either.
pub(crate) fn fall(ctx: &mut Ctx<'_>) {
    const INDOORS: u32 = 1;
    const INTERVAL: u64 = 300_000;
    let Some(header) = header(ctx.world, ctx.content) else { return };
    let weather = &header.weather;
    let (kind, chance) = if weather.chance_of_rain != 0 {
        (Precipitation::Rain, weather.chance_of_rain)
    } else {
        (Precipitation::Snow, weather.chance_of_snow)
    };
    let now = ctx.world.clock.now();
    if chance == 0 || header.flags & INDOORS != 0 || now < ctx.world.area.sky.next {
        return;
    }
    let is_falling = ctx.world.random.places.below(100) < chance;
    let sky = &mut ctx.world.area.sky;
    sky.next = now + INTERVAL;
    if is_falling != sky.is_falling {
        (sky.fallen, sky.is_falling, sky.since) = (Some(kind), is_falling, now);
    }
}

/// Lets it thunder every five to ten seconds while something falls from the sky, by the chance that the area gives. Half of
/// the time it is far away, and else there is a flash near the leader (K2 0x007a6760, 0x007a9860, 0x008911d0).
pub(crate) fn thunder(ctx: &mut Ctx<'_>) {
    let now = ctx.world.clock.now();
    if now < ctx.world.area.sky.next_thunder {
        return;
    }
    let Some(header) = header(ctx.world, ctx.content) else { return };
    let chance = header.weather.chance_of_lightning;
    if chance == 0 || weather(ctx.world, ctx.content).is_none() {
        return;
    }
    let step = ctx.world.clock.step();
    let leader = ctx.world.objects.get(ctx.world.party.leader()).map(Object::position);
    let dice = &mut ctx.world.random.places;
    let pause = 5000 + dice.below(5000) as u64;
    ctx.world.area.sky.next_thunder = now + pause;
    if dice.below(100) >= chance {
        return;
    }
    let is_near = dice.below(2) == 1;
    if let Some(leader) = leader.filter(|_| is_near) {
        let mut aside = || (dice.below(199) - 99) as f32 / 10.0;
        let position = leader + Vec3::new(aside(), aside(), 10.0);
        ctx.world.area.sky.flash = Some(Flash { position, number: 1 + dice.below(3) as u8, since: step });
        ctx.world.area.sky.next_thunder = now + pause + FLASH;
    }
    let kind = if is_near { "cl" } else { "ds" };
    if let Some(name) = ResRef::new(&format!("as_wt_thunder{kind}{}", 1 + dice.below(2))) {
        let sound = Sound { name, group: SoundGroup::Once, place: None, volume: 127, reach: None, variance: None };
        ctx.output.sounds.push(SoundEvent::Play(sound));
    }
}

/// How long the light of a flash may flicker, in milliseconds: as long as the longest clip of `fx_lightning01`.
const FLASH: u64 = 2000;

/// How an area looks as a whole.
///
/// It has one light for the day and one for the night. Few areas change between them; the others always have the same one
/// (K1 0x006058c0, 0x00606490).
pub(crate) fn settings(world: &World, content: &Content) -> AreaSettings {
    let Some(area) = header(world, content) else { return AreaSettings::default() };
    let (sun, moon) = (area.light.sun, area.light.moon);
    let hour = world.clock.hour_share();
    let night = match world.module.daytime.phase {
        _ if !area.light.day_night_cycle => f32::from(area.light.is_night),
        Phase::Day => 0.0,
        Phase::Night => 1.0,
        Phase::Dawn => 1.0 - hour,
        Phase::Dusk => hour,
    };
    let mix = |day: Rgb, dark: Rgb| color(day).lerp(color(dark), night);
    let has_fog = if night < 0.5 { sun.fog } else { moon.fog };
    let distance = |end: usize| sun.fog_range[end] + (moon.fog_range[end] - sun.fog_range[end]) * night;
    AreaSettings {
        layout: world.area.name,
        ambient: color(area.light.dynamic_ambient),
        sun: mix(sun.diffuse, moon.diffuse),
        sun_ambient: mix(sun.ambient, moon.ambient),
        fog: has_fog.then(|| Fog {
            color: world.area.sky.fog_color.unwrap_or_else(|| mix(sun.fog_color, moon.fog_color)),
            near: distance(0),
            far: distance(1),
        }),
        weather: weather(world, content),
        surroundings: area.environment_map,
    }
}

fn color(Rgb([red, green, blue]): Rgb) -> Vec3 {
    Vec3::new(red.into(), green.into(), blue.into()) / 255.0
}

/// What falls from the sky. It takes six seconds to begin and to end, and some rooms keep it out (K2 0x007a6760).
fn weather(world: &World, content: &Content) -> Option<Weather> {
    const CHANGE: f32 = 6000.0;
    let sky = &world.area.sky;
    let kind = sky.fallen?;
    let share = (world.clock.now().since(sky.since) as f32 / CHANGE).min(1.0);
    let strength = if sky.is_falling { share } else { 1.0 - share };
    let is_kept_out = room(world, content).is_some_and(|room| room.disable_weather);
    let ends = |flash: &Flash| flash.since + FLASH * Clock::STEPS_PER_SECOND / 1000;
    let flash = sky.flash.filter(|flash| world.clock.step() < ends(flash));
    (strength > 0.0 && !is_kept_out).then_some(Weather { kind, strength, flash })
}

pub(super) fn register(table: &mut Table) {
    // The time jumps forward, to the next day when it is later than that already (K1 0x00543670).
    table.add(Action::SetTime, |ctx: &mut Ctx<'_>, hour: i32, minute: i32, second: i32, millisecond: i32| {
        ctx.world.clock.advance_to(hour, minute, second, millisecond);
        pass_time(ctx);
    });
    let is = |phase: Phase| move |ctx: &mut Ctx<'_>| ctx.world.module.daytime.phase == phase;
    table.add(Action::GetIsDay, is(Phase::Day));
    table.add(Action::GetIsNight, is(Phase::Night));
    table.add(Action::GetIsDawn, is(Phase::Dawn));
    table.add(Action::GetIsDusk, is(Phase::Dusk));
    table.add(Action::SetAreaFogColor, |ctx: &mut Ctx<'_>, area: ObjectId, red: f32, green: f32, blue: f32| {
        if area == ctx.world.area.object {
            // It keeps a byte of each (K1 0x00506ae0).
            let part = |part: f32| f32::from((part * 255.0) as i64 as u8) / 255.0;
            ctx.world.area.sky.fog_color = Some(Vec3::new(part(red), part(green), part(blue)));
        }
    });
    // It changes nothing that lasts: only areas that say so have rain, those of the game always have it, and the next
    // picture takes the weather from the area again (K2 0x0069bde0, 0x007a7c60, 0x007a6760).
    table.k2(Action::EnableRain, |_: &mut Ctx<'_>, _: bool| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_has_four_phases_that_begin_when_the_module_says() {
        let phases = |dawn, dusk| (0..24).map(|hour| Phase::at(hour, dawn, dusk)).collect::<Vec<_>>();
        let usual = phases(6, 18);
        assert_eq!([usual[5], usual[6], usual[7]], [Phase::Night, Phase::Dawn, Phase::Day]);
        assert_eq!([usual[17], usual[18], usual[19]], [Phase::Day, Phase::Dusk, Phase::Night]);
        let upside_down = phases(20, 4);
        assert_eq!([upside_down[3], upside_down[4], upside_down[5]], [Phase::Day, Phase::Dusk, Phase::Night]);
        assert_eq!([upside_down[19], upside_down[20], upside_down[21]], [Phase::Night, Phase::Dawn, Phase::Day]);
        assert!(phases(7, 7).iter().all(|phase| *phase == Phase::Day));
    }
}
