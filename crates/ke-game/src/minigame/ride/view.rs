use ke_frame::{
    Camera, Instance, MinigameGun, MinigameKind, MinigameObstacle, MinigameRider, MinigameView, Place, Snapshot,
};
use ke_math::Vec3;

use super::body::Body;
use super::clips::STEP;
use super::course::Course;
use super::rider::Rider;
use super::{Ride, RideKind};
use crate::content::Content;
use crate::frame::motion;

/// The node that the camera hangs on. It looks along its -Z axis, and its Y axis is up in the picture.
const CAMERA: &str = "camerahook";

impl Ride {
    /// Puts everything that is seen of it into the picture, and the camera of the player.
    pub(crate) fn show(&self, content: &Content, picture: &mut Snapshot) {
        let Some(course) = content.course() else { return };
        let Self { player, pilot, obstacles, bullets, blasts, .. } = self;
        let riders = self.riders().flat_map(|rider| {
            let guns = rider.guns.iter().map(|gun| &gun.body);
            std::iter::once(&rider.track).chain(&rider.bodies).chain(guns)
        });
        let others = obstacles.iter().map(|obstacle| &obstacle.body).chain(bullets.iter().map(|bullet| &bullet.body));
        let bodies = riders.chain(&pilot.camera).chain(others).chain(blasts);
        let bodies = bodies.filter(|body| course.rig(body.model).is_some_and(|rig| rig.is_seen));
        picture.instances.extend(bodies.map(|body| instance(body, course)));
        picture.camera = self.camera(course).or(picture.camera);
        picture.focus = player.position();
        picture.blur = self.blur;
    }

    /// The camera hangs on the first model of the player that has a place for it, or on the track. A turret has a model of its
    /// own for it (K1 0x00671670).
    fn camera(&self, course: &Course) -> Option<Camera> {
        let bodies = match self.kind {
            RideKind::Race => self.player.bodies.iter().chain([&self.player.track]),
            RideKind::Turret => self.pilot.camera.as_slice().iter().chain([&self.player.track]),
        };
        let (eye, turn) = { bodies }.find_map(|body| body.hook(course, CAMERA))?;
        let field_of_view = course.data.view_angle;
        Some(Camera { eye, forward: turn * -Vec3::Z, up: turn * Vec3::Y, field_of_view, range: self.clip_range })
    }

    /// What screens, routes and tools can know of it.
    pub(crate) fn view(&self, content: &Content) -> Option<MinigameView> {
        let course = content.course()?;
        let rider = |rider: &Rider| MinigameRider {
            object: rider.id,
            place: rider.bodies.first().map(place).unwrap_or_default(),
            velocity: rider.bodies.first().map_or(Vec3::ZERO, |body| (body.position - body.before) / STEP),
            radius: rider.radius,
            hit_points: rider.hit_points,
            max_hit_points: rider.max_hit_points,
            is_trigger: self.place(rider.id).is_some_and(|place| course.is_trigger(place)),
        };
        let guns = self.player.guns.iter().filter_map(|gun| {
            let (position, turn) = gun.body.hook(course, "bullethook0")?;
            let bullet_speed = self.player.banks.get(&gun.bank)?.load.speed;
            Some(MinigameGun { place: Place { position, turn }, bullet_speed, cooldown: gun.cooldown })
        });
        let obstacles = self.obstacles.iter().filter_map(|obstacle| {
            let [min, max] = course.obstacle(self.place(obstacle.id)?)?.bounds;
            Some(MinigameObstacle { object: obstacle.id, min, max })
        });
        Some(MinigameView {
            kind: match self.kind {
                RideKind::Race => MinigameKind::Race,
                RideKind::Turret => MinigameKind::Turret,
            },
            player: rider(&self.player),
            offset: self.pilot.offset,
            limits: self.pilot.limits(),
            speed: self.player.speed,
            others: self.enemies.iter().map(rider).collect(),
            obstacles: obstacles.collect(),
            guns: guns.collect(),
        })
    }
}

fn place(body: &Body) -> Place {
    Place { position: body.position, turn: body.turn }
}

fn instance(body: &Body, course: &Course) -> Instance {
    let plays = course.rig(body.model).map(|rig| body.clips.plays(rig)).unwrap_or_default();
    let motions = plays.iter().map(motion).collect();
    Instance { object: body.id, model: body.model, place: place(body), motions, ..Instance::default() }
}
