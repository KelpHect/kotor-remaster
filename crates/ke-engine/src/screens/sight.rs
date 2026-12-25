use std::sync::Arc;

use ke_assets::{Assets, Model, Priority};
use ke_frame::{Camera, Instance, ObjectId, Snapshot};
use ke_math::{Vec2, Vec3};
use ke_render::Shot;
use ke_ui::Sight;

use super::bodies::Bodies;
use crate::exchange::{Moments, WorldNow};

/// The world as this picture shows it: a moment between the last two steps.
#[derive(Debug)]
pub struct Scene {
    before: Arc<Snapshot>,
    pub after: WorldNow,
    /// How far the moment is on the way from one step to the next.
    fraction: f32,
    /// The camera of the player.
    pub camera: Camera,
}

/// How far something moves in a step at most, in metres. What goes farther was put there.
const FARTHEST: f32 = 2.0;

impl Scene {
    /// The world at a moment between the last two steps. `None` without a world.
    pub fn new(moments: &Moments, fraction: f32) -> Option<Self> {
        let after = moments.now.world.clone()?;
        let before = moments.before.world.as_ref().map(|world| &world.snapshot);
        // Another area has nothing to do with the one before.
        let before = before.filter(|before| before.area.layout == after.snapshot.area.layout);
        let before = before.unwrap_or(&after.snapshot).clone();
        Some(Self { before, after, fraction, camera: Camera::default() })
    }

    /// What the renderer has to know.
    pub fn shot(&self) -> Shot<'_> {
        let (before, after) = (&*self.before, &*self.after.snapshot);
        let step = before.step as f64 + after.step.saturating_sub(before.step) as f64 * f64::from(self.fraction);
        Shot { before, after, fraction: self.fraction, camera: self.camera, seconds: (step / 60.0) as f32 }
    }

    /// Where the party's leader stands.
    pub fn focus(&self) -> Vec3 {
        self.between(self.before.focus, self.after.snapshot.focus)
    }

    /// How an object is drawn after the last step.
    pub fn instance(&self, object: ObjectId) -> Option<&Instance> {
        find(&self.after.snapshot, object)
    }

    fn between(&self, before: Vec3, after: Vec3) -> Vec3 {
        if before.distance(after) < FARTHEST { before.lerp(after, self.fraction) } else { after }
    }

    /// Where an object stands.
    fn place(&self, object: ObjectId) -> Option<Vec3> {
        let after = self.instance(object)?.place.position;
        let before = find(&self.before, object).map_or(after, |before| before.place.position);
        Some(self.between(before, after))
    }
}

fn find(snapshot: &Snapshot, object: ObjectId) -> Option<&Instance> {
    snapshot.instances.iter().find(|instance| instance.object == object)
}

/// What the screens may know of the picture.
#[derive(Debug)]
pub struct View<'a> {
    pub scene: &'a Scene,
    pub bodies: &'a Bodies,
    pub assets: &'a Assets,
}

impl View<'_> {
    /// A place in the space of an object's model, in that of the area.
    fn in_area(&self, object: ObjectId, point: Vec3) -> Option<Vec3> {
        let instance = self.scene.instance(object)?;
        Some(self.scene.place(object)? + instance.place.turn * (point * instance.scale))
    }
}

impl Sight for View<'_> {
    fn camera(&self) -> Option<Camera> {
        Some(self.scene.after.snapshot.camera.unwrap_or(self.scene.camera))
    }

    fn place(&self, object: ObjectId) -> Option<Vec3> {
        self.scene.place(object)
    }

    fn middle(&self, object: ObjectId) -> Option<Vec3> {
        let handle = self.assets.handle::<Model>(self.scene.instance(object)?.model.as_str());
        let Some(model) = self.assets.get(handle).shown() else {
            self.assets.ask(handle, Priority::Now);
            return None;
        };
        self.in_area(object, model.bounds.center())
    }

    fn node(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        let instance = self.scene.instance(object)?;
        let models = [instance.model].into_iter().chain(instance.attachments.iter().map(|part| part.model));
        models.into_iter().find_map(|model| {
            let node = self.bodies.node(self.assets, model, name)?;
            self.in_area(object, node)
        })
    }

    fn object_at(&self, _: Vec2) -> Option<ObjectId> {
        None
    }
}
