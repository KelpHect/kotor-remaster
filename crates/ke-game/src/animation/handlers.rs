//! The script actions that let objects do something with their bodies.

use ke_formats::{Game, ResRef};
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup};
use ke_reflect::Reflect;
use ke_script::Action;

use super::body::Body;
use super::hands::Switching;
use super::{Animation, flourish, is_down, on_top, override_blades, set};
use crate::clock::Time;
use crate::script::{Ctx, Table};
use crate::task::{self, Progress};

/// Something with a clip that an object is busy with: `ActionPlayAnimation`.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "AnimationTask")]
pub struct Task {
    /// What it does.
    pub animation: Animation,
    /// How fast.
    pub speed: f32,
    /// For how many seconds, when it is a loop. 0 is for one round.
    pub seconds: f32,
    /// Whether the sound of the tool was heard.
    pub is_heard: bool,
}

impl Task {
    /// The task to do something once or for one round.
    pub fn new(animation: Animation) -> Self {
        Self { animation, speed: 1.0, seconds: 0.0, is_heard: false }
    }
}

/// Does something for as long as it takes (K1 0x0057d080, K2 0x005d9da0).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, task: &mut Task, begun: Time) -> Progress {
    /// What lasts this long counts as a state. The same again right behind it is left out.
    const LONG: f32 = 30.0;
    let elapsed = ctx.world.clock.now().since(begun);
    let is_led = ctx.world.party.leader() == id;
    if is_down(ctx.world, id) {
        return Progress::Over;
    }
    let Some(object) = ctx.world.objects.get_mut(id) else { return Progress::Over };
    let Some(body) = Body::of(object, ctx.content) else { return Progress::Over };
    let Task { animation, speed, seconds, .. } = *task;
    if seconds >= LONG {
        let is_same = |next: &task::Task| matches!(next, task::Task::Animate(next) if next.animation == animation && next.speed == speed);
        object.tasks.leave_out(is_same);
    }
    let length = Some(body.millis(animation)).filter(|length| *length > 0.0).unwrap_or(1000.0);
    let millis = match speed.abs() {
        _ if seconds > 0.0 && !body.traits(animation).once => seconds * 1000.0,
        0.0 => length,
        pace => length / pace,
    };
    let (place, is_creature) = (object.position(), object.creature().is_some());
    if let Some((name, delay)) = tool(animation, ctx.content.game()).filter(|_| is_led && !task.is_heard)
        && elapsed >= delay
    {
        task.is_heard = true;
        ctx.output.sounds.push(SoundEvent::Play(Sound {
            name,
            group: SoundGroup::PlacedOnce,
            place: Some(place),
            volume: 127,
            reach: None,
            variance: None,
        }));
    }
    if elapsed >= millis as u64 {
        if is_creature {
            set(ctx.world, ctx.content, id, Animation::READY, 1.0);
        }
        return Progress::Over;
    }
    set(ctx.world, ctx.content, id, animation, speed);
    Progress::Going
}

/// The sound of the tool that belongs to an animation, and after how many milliseconds it is heard. The original only plays it
/// for the character that the player controls.
fn tool(animation: Animation, game: Game) -> Option<(ResRef, u64)> {
    let (name, delay) = match animation {
        Animation::UNLOCK_DOOR | Animation::UNLOCK_CONTAINER => ("gui_lockpick", 250),
        Animation::DISABLE_MINE
        | Animation::RECOVER_FROM_DOOR
        | Animation::RECOVER_FROM_CONTAINER
        | Animation::RECOVER_MINE => ("gui_minedisarm", 750),
        Animation::SET_MINE => ("gui_minearm", 750),
        Animation::CUT_DOOR if game == Game::K2 => ("gui_doorsaber", 0),
        _ => return None,
    };
    Some((ResRef::new(name)?, delay))
}

pub(crate) fn register(table: &mut Table) {
    super::scenery::register(table);
    table.add(
        Action::SetLightsaberPowered,
        |ctx: &mut Ctx<'_>, id: ObjectId, overrides: bool, is_on: bool, slowly: bool| {
            let switching = if slowly { Switching::Slowly } else { Switching::AtOnce };
            override_blades(ctx, id, overrides, is_on, switching);
        },
    );
    table.k2(Action::CreatureFlourishWeapon, flourish);
    table.k2(Action::PlayOverlayAnimation, |ctx: &mut Ctx<'_>, id: ObjectId, constant: i32| {
        // The scripts have a constant for this one only (K2 0x0068f440).
        if constant == 123 && ctx.world.objects.get(id).is_some_and(|object| object.creature().is_some()) {
            on_top(ctx.world, ctx.content, id, Animation::DIVE_ROLL);
        }
    });
    table.add(Action::ActionPlayAnimation, |ctx: &mut Ctx<'_>, constant: i32, speed: f32, seconds: f32| {
        play(ctx, constant, speed, seconds, Place::Behind);
    });
    table.add(Action::PlayAnimation, |ctx: &mut Ctx<'_>, constant: i32, speed: f32, seconds: f32| {
        play(ctx, constant, speed, seconds, Place::Instead);
    });
}

/// Where a task goes that a script gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Behind the others.
    Behind,
    /// In the place of all others.
    Instead,
}

/// K1 0x00540550, K2 0x0068db00. With a negative time it isn't a task: a loop starts at once, before the tasks that wait, and
/// everything else is left out.
fn play(ctx: &mut Ctx<'_>, constant: i32, speed: f32, seconds: f32, place: Place) {
    let caller = ctx.caller();
    let game = ctx.content.game();
    let Some(object) = ctx.world.objects.get_mut(caller) else { return };
    let animation = if let Some(creature) = object.creature() {
        let look = ctx.content.looks().creature(creature.appearance);
        of_creature(constant, game, look.is_some_and(|look| look.kind.is_person()))
    } else if object.placeable().is_some() {
        of_placeable(constant)
    } else {
        return;
    };
    if seconds < 0.0 {
        let last_loop = if game == Game::K1 { 32 } else { 46 };
        if (0..=last_loop).contains(&constant) || game == Game::K2 && constant > 10000 {
            // It keeps the speed of what the object did before.
            let speed = object.animation.speed();
            set(ctx.world, ctx.content, caller, animation, speed);
        }
        return;
    }
    if !object.commandable {
        return;
    }
    if place == Place::Instead {
        task::clear(ctx.world, caller);
    }
    if let Some(object) = ctx.world.objects.get_mut(caller) {
        object.tasks.push(task::Task::Animate(Task { animation, speed, seconds, is_heard: false }));
    }
}

/// What the constants of scripts mean for a creature.
fn of_creature(constant: i32, game: Game, is_person: bool) -> Animation {
    let k2 = game == Game::K2;
    Animation(match constant {
        1 => 10052,
        2 => 10030,
        3 => 10032,
        4 => 10033,
        5..=9 => 10038 + (constant - 5) as u16,
        10 => 10059,
        11 => 10060,
        12 => 10057,
        13 => 10058,
        14..=18 => 10120 + (constant - 14) as u16,
        19 if k2 => 10001,
        19 | 20 => 10118,
        21 => 10023,
        22 => 10137,
        23 => 10139,
        24 => 10151,
        25 => 10152,
        26 => 10006,
        27 => 10154,
        28 => 10155,
        29 => 10160,
        30 => 10156,
        31 => 10163,
        32 => 10164,
        33 if k2 => 10165,
        34 if k2 => 10128,
        35 if k2 => 10418,
        36..=40 if k2 => 10424 + (constant - 36) as u16,
        41 | 124 if k2 => 10414,
        // Nobody gave it a meaning, so it is a row of the table.
        42 if k2 => 42,
        43 if k2 => 10022,
        44 if k2 => 10133,
        45 if k2 => 10150,
        46 if k2 => 10419,
        100 => 10053,
        101 => 10054,
        102 => 10055,
        103 => 10056,
        104 => 10034,
        105 => 10035,
        106 => 10029,
        107 => 10028,
        108..=110 => 10044,
        112 if is_person => 10070,
        113 => 10125,
        114 => 10126,
        115 => 10127,
        116 if !k2 => 10150,
        117 => 10129,
        118 => 10130,
        119 => 10142,
        120 => 10159,
        121 if k2 => 10017,
        122 if k2 => 10021,
        // More than 10000 is a row of the table.
        10001.. if k2 => (constant - 10000) as u16,
        _ => 10000,
    })
}

/// What the constants of scripts mean for a placeable.
fn of_placeable(constant: i32) -> Animation {
    Animation(match constant {
        200..=203 => 10073 + (constant - 200) as u16,
        204..=206 => 10106 + (constant - 204) as u16,
        207..=213 => 10110 + (constant - 207) as u16,
        _ => 10000,
    })
}
