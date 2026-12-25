//! What is seen and heard of a shot. When it hurts somebody, `blow.rs` knows without it.

use ke_formats::ResRef;
use ke_frame::{FlightEnd, FlightStart, Leg, ObjectId, SoundGroup};
use ke_math::Vec3;
use ke_rules::{FeatId, Slot};

use super::blow::{Blow, FLIGHT, Outcome, stray};
use crate::content::Content;
use crate::effect::{self, Kind};
use crate::flight::{self, End, Throw};
use crate::object::Object;
use crate::script::Ctx;

/// The row of `ammunitiontypes.2da` for the weapon in one of somebody's hands.
pub(super) fn ammunition(ctx: &Ctx<'_>, shooter: &Object, is_left: bool) -> Option<usize> {
    let slot = if is_left { Slot::LeftWeapon } else { Slot::RightWeapon };
    let weapon = ctx.world.objects.get(shooter.creature()?.goods.worn.get(slot)?)?.item()?;
    let table = ctx.content.table("baseitems")?;
    usize::try_from(table.int(weapon.base.0.into(), table.column("ammunitiontype"))?).ok()
}

/// Whether energy shields stop these bolts.
pub(super) fn is_stopped(content: &Content, ammunition: usize) -> bool {
    let table = content.table("ammunitiontypes");
    table.and_then(|table| table.int(ammunition, table.column("shieldhit"))).is_some_and(|value| value != 0)
}

/// A weapon fires. All bolts are seen and heard, also those that were never aimed (K1 0x005b49c0, 0x006501b0).
pub(super) fn fire(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, blow: &Blow) {
    /// How high a shot is heard.
    const CHEST: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    let Some(shooter) = ctx.world.objects.get(id) else { return };
    let from = shooter.position() + CHEST;
    let Some(row) = ammunition(ctx, shooter, blow.fires_left) else { return };
    let strong = [FeatId::POWER_BLAST, FeatId::IMPROVED_POWER_BLAST, FeatId::MASTER_POWER_BLAST];
    let strength = u8::from(blow.feat.is_some_and(|feat| strong.contains(&feat)));
    let table = ctx.content.table("ammunitiontypes");
    let name = |column: &str| table.and_then(|table| ResRef::new(table.text(row, table.column(column))?));
    let shot = name(&format!("shotsound{strength}"));
    if let Some(model) = name(&format!("model{strength}")) {
        let sound = name(&format!("impactsound{strength}"));
        let flash = name("muzzleflash");
        let (legs, leaves_mark) = way(ctx, id, target, blow);
        let parried_by = matches!(blow.result, Outcome::Deflected | Outcome::Returned).then_some(target);
        let end = End { sound, leaves_mark };
        let start = FlightStart::Weapon { is_left: blow.fires_left };
        flight::launch(
            ctx.world,
            Throw { from: id, start, model, clip: "travel01", flash, legs, end, parried_by, takes_weapon: false },
        );
    }
    if let Some(shot) = shot {
        flight::play(ctx, shot, SoundGroup::Combat, from);
    }
}

/// The way of a bolt, and whether it ends at a wall. One that is stopped goes on in another direction, and one that is sent
/// back takes as long for that as for the way there (K1 0x005b6f30, 0x006d50f0, 0x006d5250, 0x006d53a0).
fn way(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, blow: &Blow) -> (Vec<Leg>, bool) {
    let node = |name| ResRef::new(name).unwrap_or_default();
    let leg = |to, millis| Leg { to, millis, push: None, stops_before: 0.0 };
    match blow.result {
        Outcome::Hit | Outcome::Critical | Outcome::Certain => {
            (vec![leg(FlightEnd::Body(target, node("impact")), blow.flight)], false)
        }
        Outcome::Miss => (vec![leg(FlightEnd::Place(blow.goal), blow.flight)], true),
        Outcome::Returned => {
            let there = leg(FlightEnd::Body(target, node("impact_bolt")), blow.flight);
            (vec![there, leg(FlightEnd::Body(id, node("impact")), blow.flight)], false)
        }
        Outcome::Deflected | Outcome::Shielded => {
            let objects = &ctx.world.objects;
            let (Some(me), Some(them)) = (objects.get(id), objects.get(target)) else { return (Vec::new(), false) };
            let goal = stray(ctx.content, them, me, &mut ctx.world.random.combat);
            let millis = (goal.distance(them.position()) * FLIGHT) as u32;
            let radius = if blow.result == Outcome::Shielded { radius(ctx.content, them) } else { 0.0 };
            let there = Leg { stops_before: radius, ..leg(FlightEnd::Body(target, node("impact_bolt")), blow.flight) };
            (vec![there, leg(FlightEnd::Place(goal), millis)], true)
        }
    }
}

/// How far the shield of a creature reaches, in metres. Only some droids have one with a size (K1 0x006501b0).
fn radius(content: &Content, object: &Object) -> f32 {
    let find = || {
        let row = usize::try_from(effect::int(object.effects.of(Kind::ForceShield).next()?, 0)).ok()?;
        let (table, appearance) = (content.table("forceshields")?, object.creature()?.appearance);
        let is_own = |number: &i32| table.int(row, table.column(&format!("Appearance_0{number}"))) == Some(appearance);
        table.float(row, table.column(&format!("Radius_0{}", (1..=4).find(is_own)?)))
    };
    find().unwrap_or(0.0)
}
