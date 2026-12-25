//! Placeables: containers, computers, furniture and whatever else stands around.

use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::item::Contents;
use crate::object::{Lock, Object};
use crate::script::{Ctx, Table};

/// What only placeables have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Placeable {
    /// The row in `placeables.2da`.
    pub appearance: i32,
    /// How far its walkmesh is turned, in radians against the clock from the model's own direction.
    pub bearing: f32,
    /// Whether creatures can use it.
    pub usable: bool,
    /// Whether it can be anybody's enemy. Its appearance says so (K1 0x00587170).
    pub hostile: bool,
    /// How it stands.
    pub pose: Pose,
    /// Its lock.
    pub lock: Lock,
    /// Whether its light is on. Only a few kinds have a light.
    pub lit: bool,
    /// What is in it.
    pub contents: Contents,
}

/// How a placeable stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Pose {
    /// As its model is made.
    #[default]
    Resting,
    /// Open.
    Open,
    /// Shut.
    Closed,
    /// Broken.
    Destroyed,
    /// Switched on.
    On,
    /// Switched off.
    Off,
    /// One of the ten movements that only scripts start, from 1.
    Loop(u8),
}

impl Pose {
    /// The pose with this number in a template (K1 0x00585670).
    pub(crate) fn from_file(number: u8) -> Self {
        match number {
            1 => Self::Open,
            2 => Self::Closed,
            3 => Self::Destroyed,
            4 => Self::On,
            5 => Self::Off,
            _ => Self::Resting,
        }
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::SetPlaceableIllumination, set_placeable_illumination);
    table.add(Action::GetPlaceableIllumination, |ctx: &mut Ctx<'_>, target: ObjectId| {
        let placeable = ctx.world.objects.get(target).and_then(Object::placeable);
        placeable.is_some_and(|placeable| placeable.lit && has_light(ctx, placeable.appearance))
    });
    table.k2(Action::RemoveHeartbeat, |ctx: &mut Ctx<'_>, target: ObjectId| {
        if let Some(object) = ctx.world.objects.get_mut(target).filter(|object| object.placeable().is_some()) {
            object.hooks.set(crate::object::Hook::Heartbeat, Default::default());
        }
    });
}

/// Does nothing to a kind that has no light (K1 0x00585080).
fn set_placeable_illumination(ctx: &mut Ctx<'_>, target: ObjectId, on: bool) {
    let appearance = ctx.world.objects.get(target).and_then(Object::placeable).map(|placeable| placeable.appearance);
    if !appearance.is_some_and(|appearance| has_light(ctx, appearance)) {
        return;
    }
    if let Some(placeable) = ctx.world.objects.get_mut(target).and_then(Object::placeable_mut) {
        placeable.lit = on;
    }
}

fn has_light(ctx: &Ctx<'_>, appearance: i32) -> bool {
    let color = ctx
        .content
        .table("placeables")
        .and_then(|table| table.int(usize::try_from(appearance).ok()?, table.column("lightcolor")));
    color.is_some()
}
