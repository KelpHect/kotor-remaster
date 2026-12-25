//! What is seen and heard of a power when somebody lets it go (K1 0x00650b90, 0x00696250).

use ke_formats::ResRef;
use ke_frame::{EffectLook, EffectTarget, FlightEnd, FlightStart, Leg, ObjectId, SoundGroup};
use ke_math::Vec3;
use ke_math::real::{atan2, ln, sin_cos};
use ke_rules::{FlightPath, Power};

use super::Cast;
use crate::content::Content;
use crate::effect;
use crate::flight::{self, End, Throw};
use crate::object::Object;
use crate::random::Random;
use crate::script::Ctx;

/// Shows the picture at the caster's hand, plays the sound, and lets fly what flies to the target for so many milliseconds.
pub(super) fn show(ctx: &mut Ctx<'_>, caster: ObjectId, cast: &Cast, path: Option<FlightPath>, millis: u32) {
    /// How high a power is heard.
    const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    let Some(object) = ctx.world.objects.get(caster) else { return };
    let (from, is_creature) = (object.position(), object.creature().is_some());
    let to = ctx.world.objects.get(cast.target).map_or(cast.place, Object::position);
    let cell = |column| cell(ctx.content, cast, column);
    let [hand, sound, start] = ["casthandvisual", "castsound", "projspwnpoint"].map(cell);
    if let Some(model) = hand.and_then(ResRef::new).filter(|_| is_creature) {
        effect::flash(ctx.world, EffectLook::Hand(model), EffectTarget::Object(caster));
    }
    if let Some(sound) = sound.and_then(ResRef::new) {
        flight::play(ctx, sound, SoundGroup::Spell, from + CHEST);
    }
    let power = ctx.content.rules().and_then(|rules| rules.power(cast.power));
    let Some(projectile) = power.and_then(|power: &Power| power.projectile) else { return };
    let push = push(path.unwrap_or(projectile.path), to - from, millis, &mut ctx.world.random.effects);
    let node = match start.map(str::to_ascii_lowercase).as_deref() {
        Some("hand") => "handconjure",
        Some("head") => "headconjure",
        Some("throw") => "rhand",
        _ => "",
    };
    let throw = Throw {
        from: caster,
        start: FlightStart::Node(ResRef::new(node).unwrap_or_default()),
        model: projectile.model,
        clip: "travel01",
        flash: None,
        legs: vec![Leg { to: FlightEnd::Place(to), millis, push, stops_before: 0.0 }],
        end: End::default(),
        parried_by: None,
        takes_weapon: false,
    };
    flight::launch(ctx.world, throw);
}

fn cell<'a>(content: &'a Content, cast: &Cast, column: &str) -> Option<&'a str> {
    let table = content.table("spells")?;
    table.text(cast.power.0.into(), table.column(column))
}

/// How fast something starts that doesn't fly straight, in metres per second (K1 0x006d33c0).
///
/// A grenade swings out up to a right angle to one side or the other, and up. The original takes the sides in turn.
fn push(path: FlightPath, way: Vec3, millis: u32, random: &mut Random) -> Option<Vec3> {
    const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);
    let seconds = (millis > 0).then_some(millis as f32 / 1000.0)?;
    match path {
        FlightPath::Ballistic | FlightPath::HighBallistic => Some(way / seconds - GRAVITY * seconds / 2.0),
        FlightPath::Grenade => {
            let ahead = way.normalize_or_zero();
            let swing = f64::from(random.below(900)) * 0.1;
            let swing = if random.below(2) == 0 { swing } else { -swing };
            let (sin, cos) = sin_cos(atan2(ahead.y.into(), ahead.x.into()) + swing.to_radians());
            let up = random.below(100) as f32 * 0.01;
            let most = (ln(way.length().into()) / std::f64::consts::LN_2).abs() as i32 + 1;
            let speed = 3.0 + random.below(most) as f32;
            Some(Vec3::new(cos as f32, sin as f32, up).normalize_or_zero() * speed)
        }
        _ => None,
    }
}
