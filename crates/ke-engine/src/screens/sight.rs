use std::sync::Arc;
use std::time::Instant;

use ke_assets::{Assets, Model, Priority};
use ke_frame::{Camera, Instance, ObjectId, Snapshot};
use ke_math::{Segment, Vec2, Vec3};
use ke_render::{Renderer, Shot};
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
    /// The world at a moment between the last two steps of the game, or without a clock after the last one. It is seen a step
    /// late, so that there is always a step to go to. `None` without a world.
    pub fn new(moments: &Moments, now: Option<Instant>) -> Option<Self> {
        let after = moments.now.world.clone()?;
        // Another area has nothing to do with the one before.
        let before = moments.before.as_ref().filter(|before| before.area.layout == after.snapshot.area.layout);
        let before = before.unwrap_or(&after.snapshot).clone();
        let passed = |now: Instant| now.saturating_duration_since(after.since).as_secs_f32();
        let fraction = now.map_or(1.0, |now| (passed(now) / after.lasts.as_secs_f32()).min(1.0));
        Some(Self { before, after, fraction, camera: Camera::default() })
    }

    /// What the renderer has to know.
    pub fn shot(&self) -> Shot<'_> {
        let (before, after) = (&*self.before, &*self.after.snapshot);
        Shot { before, after, fraction: self.fraction, camera: self.camera, seconds: (self.step() / 60.0) as f32 }
    }

    /// The step that this picture shows, with the part of the way to the next one.
    pub fn step(&self) -> f64 {
        let (before, after) = (self.before.step, self.after.snapshot.step);
        before as f64 + after.saturating_sub(before) as f64 * f64::from(self.fraction)
    }

    /// Where the party's leader stands.
    pub fn focus(&self) -> Vec3 {
        self.between(self.before.focus, self.after.snapshot.focus)
    }

    /// How an object is drawn after the last step.
    pub fn instance(&self, object: ObjectId) -> Option<&Instance> {
        find(&self.after.snapshot, object)
    }

    /// Where those stand that the camera of the player doesn't go through, and how near it comes to them. It goes through
    /// the one that it follows.
    pub fn crowd(&self) -> Vec<(Vec3, f32)> {
        let followed = self.after.snapshot.follow.map(|follow| follow.object);
        let stands = |instance: &Instance| Some((self.place(instance.object)?, instance.camera_space));
        let all = self.after.snapshot.instances.iter();
        let others = all.filter(|instance| instance.camera_space > 0.0 && Some(instance.object) != followed);
        others.filter_map(stands).collect()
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
    /// Whoever has drawn the last picture knows where everything was in it. Without a window nobody has.
    pub renderer: Option<&'a Renderer>,
    pub bodies: &'a Bodies,
    pub assets: &'a Assets,
    pub leader: ObjectId,
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
}

/// How far away something can be to be pointed at, in metres.
const SIGHT: f32 = 200.0;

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
        if let Some(renderer) = self.renderer {
            return renderer.middle(object);
        }
        let handle = self.assets.handle::<Model>(self.scene.instance(object)?.model.as_str());
        let Some(model) = self.assets.get(handle).shown() else {
            self.assets.ask(handle, Priority::Now);
            return None;
        };
        self.in_area(object, model.bounds.center())
    }

    fn node(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        if let Some(renderer) = self.renderer {
            return renderer.node(object, name);
        }
        let instance = self.scene.instance(object)?;
        let models = [instance.model].into_iter().chain(instance.attachments.iter().map(|part| part.model));
        models.into_iter().find_map(|model| {
            let node = self.bodies.node(self.assets, model, name)?;
            self.in_area(object, node)
        })
    }

    fn object_at(&self, pixel: Vec2) -> Option<ObjectId> {
        let camera = Sight::camera(self)?;
        let half = Vec2::new(self.size[0] as f32, self.size[1] as f32) / 2.0;
        let [right, down] = ((pixel - half) / half.y * (camera.field_of_view / 2.0).to_radians().tan()).to_array();
        let way = camera.forward + camera.forward.cross(camera.up) * right - camera.up * down;
        self.renderer?.object_at(Segment { from: camera.eye, to: camera.eye + way * SIGHT }, self.leader)
    }
}
