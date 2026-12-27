//! The player steers the leader of the party (K1 0x00679940).

use std::f32::consts::{PI, TAU};

use ke_formats::area::Are;
use ke_formats::{ResId, ResType};
use ke_frame::{ObjectId, StepInput};
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use super::follow;
use super::sweep::Contact;
use super::terrain::{Line, Terrain, Walker, Way};
use super::walk::STEP;
use crate::animation::{self, Animation};
use crate::combat::is_down;
use crate::content::Content;
use crate::object::Object;
use crate::script::Ctx;
use crate::task;
use crate::trigger;
use crate::world::World;

/// What the game remembers of how the player steers. Vectors are seen from the camera: x to the right, y ahead.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Control {
    /// Who is steered.
    creature: ObjectId,
    /// Where the player steered in the last step.
    input: Vec2,
    velocity: Vec2,
    /// How fast the creature went in the last step, in metres per second. 0 when it was too slow to go at all.
    speed: f32,
    /// How many seconds more the player has to hold on before the creature leaves its tasks. 0 when the player doesn't.
    wait: f32,
    /// The player looks around with the eyes of the creature.
    looks: bool,
}

impl Control {
    /// Whether the player looks around with the leader's own eyes.
    pub fn is_free_look(&self) -> bool {
        self.looks
    }

    /// How fast the player lets the leader go, in metres per second. When something is in the way he runs on the spot. 0
    /// when he stands or does something else.
    pub fn speed(&self) -> f32 {
        self.speed
    }
}

/// Up to this speed a creature stays where it is.
const TOO_SLOW: f32 = 1.0;
/// Up to this share of its top speed it walks, and runs above (K1 0x007a22f4).
const WALKING: f32 = 0.6;

/// Lets the player look around with the leader's own eyes, unless the leader does something, lies on the ground or talks (K1
/// 0x00621210, K2 0x007b12c0).
pub(crate) fn look_around(world: &mut World, looks: bool) {
    let leader = world.party.leader();
    let is_idle = world.objects.get(leader).is_some_and(|leader| leader.tasks.is_empty());
    let looks = looks && is_idle && can_look(world, leader);
    if world.control.creature != leader {
        world.control = Control { creature: leader, ..Control::default() };
    }
    world.control.looks = looks;
}

fn can_look(world: &World, leader: ObjectId) -> bool {
    !world.dialogue.holds_leader() && !is_down(world, leader) && world.minigame.ride.is_none()
}

/// Moves the leader as the player steers. It turns towards where the player wants to go, faster when it is slow, and always
/// goes where it faces.
pub(crate) fn steer(ctx: &mut Ctx<'_>, input: &StepInput) {
    let leader = ctx.world.party.leader();
    if ctx.world.control.creature != leader {
        ctx.world.control = Control { creature: leader, ..Control::default() };
    }
    let Some(walker) = Walker::new(ctx.world, ctx.content, leader, ObjectId::INVALID) else {
        ctx.world.control = Control::default();
        return;
    };
    // Whoever goes through a door to another module can't turn back (K1 0x00506b30), and nobody walks away from a talk.
    let is_free = ctx.world.area.crossing.is_none() && !ctx.world.dialogue.holds_leader();
    let looks = ctx.world.control.looks && can_look(ctx.world, leader);
    ctx.world.control.looks = looks;
    // The leader looks where the player does, and goes nowhere (K1 0x0063fe10).
    let is_free = is_free && !looks;
    if looks && let Some(leader) = ctx.world.objects.get_mut(leader) {
        leader.orientation = Vec2::from_angle(input.heading).extend(0.0);
    }
    let wish = if is_free { input.movement } else { Vec2::ZERO };
    let wish = if wish.length_squared() > 1.0 { wish.normalize() } else { wish };
    let wish = leave_tasks(ctx.world, wish);

    let drive = walker.body.drive;
    let sneaks = ctx.world.objects.get(leader).and_then(Object::creature).is_some_and(|leader| leader.manner.sneaks);
    let (top_speed, acceleration) =
        if sneaks { (drive.sneaking_speed, 15.0) } else { (drive.top_speed, drive.acceleration) };
    if top_speed <= 0.0 {
        return;
    }
    let is_acting = animation::is_acting(ctx.world, ctx.content, leader);
    let Some(object) = ctx.world.objects.get_mut(leader) else { return };
    let control = &mut ctx.world.control;
    let was_moving = control.speed > 0.0;
    let from = object.position();
    let mut facing = object.orientation.truncate();
    if wish != Vec2::ZERO && control.speed > 0.1 {
        let ahead = Vec2::from_angle(input.heading);
        let wanted = ahead * wish.y - ahead.perp() * wish.x;
        let slowness = 1.0 - control.velocity.length() / top_speed;
        let [slowest, fastest] = turning_rates(ctx.world.area.name, ctx.content);
        let rate = (fastest - slowest) * slowness + slowest;
        facing = turned(facing, wanted, rate.to_radians() * STEP);
    }
    let last = std::mem::replace(&mut control.input, wish);
    control.speed = 0.0;
    let stands = |world: &mut World| {
        if was_moving {
            animation::set(world, ctx.content, leader, Animation::PAUSE, 1.0);
        }
    };
    if wish == Vec2::ZERO && control.velocity.abs().max_element() < 0.25 {
        control.velocity = Vec2::ZERO;
        return stands(ctx.world);
    }
    // Somebody who no longer steers to the side stops going there at once.
    match (wish.x == 0.0, wish.y == 0.0) {
        (true, false) => control.velocity.x = 0.0,
        (false, true) => control.velocity.y = 0.0,
        _ => {}
    }
    // Slow bodies also gain speed slowly (K1 0x00679870).
    let acceleration = acceleration * if top_speed <= 1.8 { top_speed / 1.8 } else { 1.0 };
    let way = accelerate(&mut control.velocity, [last, wish], acceleration, top_speed).length();
    if way == 0.0 {
        return stands(ctx.world);
    }
    object.orientation = facing.extend(0.0);
    let speed = control.velocity.length();
    if speed <= TOO_SLOW {
        return stands(ctx.world);
    }
    control.speed = speed;
    // Somebody with tasks or in the middle of a conversation can't be steered.
    if !object.tasks.is_empty() || is_acting {
        return;
    }
    animation::set(ctx.world, ctx.content, leader, animation_at(speed, top_speed), 1.0);
    let terrain = Terrain::new(ctx.world, ctx.content);
    if let Some(to) = slide(&terrain, &walker, from, from.truncate() + facing * way) {
        trigger::walk(ctx.world, leader, to);
        follow::leave_trail(ctx.world, ctx.content, &terrain, &walker);
    }
}

/// Whether somebody of the party walks or runs at a speed.
pub(super) fn animation_at(speed: f32, top_speed: f32) -> Animation {
    if speed <= top_speed * WALKING { Animation::WALK } else { Animation::RUN }
}

/// Lets a creature leave its tasks when the player holds on for long enough. Until then it doesn't listen, and gives back no
/// wish (K1 0x006227e0).
fn leave_tasks(world: &mut World, wish: Vec2) -> Vec2 {
    const PATIENCE: f32 = 0.3;
    /// So much longer it takes for somebody who hardly steers.
    const AGAIN: f32 = 0.1;
    let is_leader_bound = world.combat.is_leader_bound;
    let control = &mut world.control;
    let creature = control.creature;
    let object = world.objects.get(creature).filter(|object| !object.tasks.is_empty() && wish != Vec2::ZERO);
    let Some(object) = object else {
        control.wait = 0.0;
        return wish;
    };
    if is_leader_bound && object.creature().is_some_and(|creature| creature.combat.is_alert()) {
        control.wait = 0.0;
        return Vec2::ZERO;
    }
    let wait = if control.wait > 0.0 { control.wait } else { PATIENCE };
    control.wait = wait - STEP;
    if control.wait > 0.0 {
        return Vec2::ZERO;
    }
    if wish.abs().max_element() > 0.25 {
        task::clear(world, creature);
    } else if object.commandable {
        control.wait = AGAIN;
    }
    wish
}

/// How fast the leader turns in degrees per second, at full speed and when it stands.
fn turning_rates(area: ke_formats::ResRef, content: &Content) -> [f32; 2] {
    let style = content.get::<Are>(ResId::new(area, ResType::ARE)).map_or(0, |area| area.camera_style);
    let table = content.table("camerastyle");
    let rate = |column: &str| table?.float(usize::try_from(style).ok()?, table?.column(column));
    [rate("minturnrate").unwrap_or(150.0), rate("maxturnrate").unwrap_or(1500.0)]
}

/// A direction turned towards another by at most `most` radians.
fn turned(facing: Vec2, wanted: Vec2, most: f32) -> Vec2 {
    /// A tenth of a degree isn't worth a turn.
    const LEAST: f32 = 0.001_745_33;
    let mut angle = wanted.to_angle() - facing.to_angle();
    angle -= TAU * ((angle + PI) / TAU).floor();
    if angle.abs() <= LEAST { facing } else { Vec2::from_angle(facing.to_angle() + angle.clamp(-most, most)) }
}

/// Changes a velocity over one step, in which the input goes from the first to the second. The body gains speed by it and
/// loses as much at its top speed. Gives back the way it goes (Runge-Kutta of the fourth order, as in the original).
fn accelerate(velocity: &mut Vec2, [last, wish]: [Vec2; 2], acceleration: f32, top_speed: f32) -> Vec2 {
    let change = |velocity: Vec2, input: Vec2| (input * acceleration - velocity * (acceleration / top_speed)) * STEP;
    let (first, middle) = (*velocity, (last + wish) * 0.5);
    let one = change(first, last);
    let second = first + one * 0.5;
    let two = change(second, middle);
    let third = first + two * 0.5;
    let three = change(third, middle);
    let fourth = first + three;
    let four = change(fourth, wish);
    *velocity = first + one / 6.0 + two / 3.0 + three / 3.0 + four / 6.0;
    (first / 6.0 + second / 3.0 + third / 3.0 + fourth / 6.0) * STEP
}

/// Where a body gets that is on its way to a place: along the walls that stop it, and around corners. Nothing when it is
/// stuck (K1 0x00614b90).
fn slide(terrain: &Terrain<'_>, walker: &Walker, mut from: Vec3, mut to: Vec2) -> Option<Vec3> {
    const TRIES: u32 = 6;
    let direction = (to - from.truncate()).normalize_or_zero();
    // How a wall leads to the side, seen against the way of the body.
    let aside = |normal: Vec2| normal.perp().dot(-direction);
    let mut last = Vec2::ZERO;
    for _ in 0..TRIES {
        let (mut way, mut contact) = terrain.way_and_contact(walker, from.truncate(), to);
        if let Way::Creature(_) = way
            && !terrain.can_stand(walker, from)
        {
            // Somebody has come too near. It steps aside first.
            from = terrain.safe_place(walker, from, 1.0, Line::Free).unwrap_or(from);
            (way, contact) = terrain.way_and_contact(walker, from.truncate(), to);
        }
        match way {
            Way::Clear => return Some(terrain.on_floor(to)),
            Way::Gap => return None,
            Way::Wall | Way::Thing(_) | Way::Creature(_) => {}
        }
        // Two walls that lead to different sides are a corner from which there is no way on.
        let normal = match contact? {
            Contact::Wall { place, normal } => {
                if aside(normal) * aside(last) < 0.0 {
                    return None;
                }
                to -= normal * normal.dot(to - place);
                normal
            }
            Contact::Corner(corner) => {
                let normal = (from.truncate() - corner).normalize_or_zero();
                let step = if aside(normal) * aside(last) < 0.0 { 0.03 } else { 0.06 };
                let is_on_the_right = direction.perp_dot(corner - from.truncate()) <= 0.0;
                to = from.truncate() + direction.perp() * if is_on_the_right { step } else { -step };
                normal
            }
            Contact::Inside => return None,
        };
        last = normal;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_gains_speed_up_to_its_top_speed() {
        let mut velocity = Vec2::ZERO;
        let mut way = 0.0;
        for _ in 0..60 {
            way += accelerate(&mut velocity, [Vec2::Y; 2], 50.0, 5.4).length();
        }
        assert!((velocity.y - 5.4).abs() < 0.01 && velocity.x == 0.0, "{velocity:?}");
        // What the acceleration costs of the way is the square of the top speed by the acceleration.
        assert!((way - (5.4 - 5.4 * 5.4 / 50.0)).abs() < 0.01, "{way}");
        // Half of the input is half of the speed.
        for _ in 0..60 {
            accelerate(&mut velocity, [Vec2::Y * 0.5; 2], 50.0, 5.4);
        }
        assert!((velocity.y - 2.7).abs() < 0.01, "{velocity:?}");
    }

    #[test]
    fn a_turn_goes_the_shorter_way_and_only_so_far() {
        let degrees = |facing: f32, wanted: f32, most: f32| {
            let direction = |degrees: f32| Vec2::from_angle(degrees.to_radians());
            let to = turned(direction(facing), direction(wanted), most.to_radians());
            to.to_angle().to_degrees().round() as i32
        };
        assert_eq!([degrees(0.0, 90.0, 20.0), degrees(0.0, -90.0, 20.0), degrees(0.0, 10.0, 20.0)], [20, -20, 10]);
        assert_eq!([degrees(170.0, -170.0, 5.0), degrees(-170.0, 170.0, 5.0)], [175, -175]);
    }
}
