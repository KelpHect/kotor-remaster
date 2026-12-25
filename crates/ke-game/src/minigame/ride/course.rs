use std::collections::BTreeMap;
use std::iter;
use std::sync::{Arc, OnceLock};

use ke_formats::area::{Are, Follower, MiniGame, MiniGameScripts};
use ke_formats::model::Model;
use ke_formats::{Lyt, LytModel, ReadError, ResId, ResRef, ResType, Resources};
use ke_math::Vec3;

use super::RideKind;
use super::handlers::is_same;
use super::hit::{self, BUMP};
use super::rig::Rig;
use crate::content::Content;
use crate::module;

/// The models of the race or the turret of an area, as long as the area is there.
#[derive(Debug, Default)]
pub(crate) struct Files {
    /// They have all that is in them. Other rules only need to know how long a clip is; here hooks, guns and hit boxes move
    /// with the clips.
    models: BTreeMap<ResRef, Arc<Model>>,
    course: OnceLock<Option<Course>>,
}

impl Files {
    /// Reads the models that the area file and the layout in `content` name.
    pub fn read(content: &Content, resources: &Resources) -> Result<Self, ReadError> {
        let mut files = Self::default();
        let mut open = models(content);
        while let Some(name) = open.pop() {
            let [model, vertices] = [ResType::MDL, ResType::MDX].map(|kind| ResId::new(name, kind));
            let is_there = [model, vertices].iter().all(|id| resources.find(*id).is_some());
            if !is_there || files.models.contains_key(&name) {
                continue;
            }
            match Model::read(&resources.read(model)?, &resources.read(vertices)?) {
                Ok(model) => {
                    open.extend(model.supermodel);
                    files.models.insert(name, Arc::new(model));
                }
                Err(error) => ke_log::error!("{model}: {error}"),
            }
        }
        Ok(files)
    }

    /// Takes in a model.
    pub fn insert(&mut self, name: ResRef, model: Arc<Model>) {
        self.models.insert(name, model);
    }

    /// The race or the turret that is put together from the models and the rest of the content.
    pub fn course(&self, content: &Content) -> Option<&Course> {
        self.course.get_or_init(|| Course::new(content, self)).as_ref()
    }

    /// A model with all the clips that it can play.
    fn rig(&self, name: ResRef) -> Option<Rig> {
        /// No model builds on more than a few others. This is for two that build on each other.
        const MOST: usize = 16;
        let above = |model: &Arc<Model>| self.models.get(&model.supermodel?).cloned();
        let models = iter::successors(self.models.get(&name).cloned(), above).take(MOST);
        Some(models.collect()).filter(|models: &Vec<_>| !models.is_empty()).map(Rig::new)
    }
}

/// What the files say about the race or the turret of an area. It never changes.
#[derive(Debug)]
pub(crate) struct Course {
    /// What it is.
    pub kind: RideKind,
    /// What the area file says.
    pub data: MiniGame,
    /// What stands on the track, in the order of the layout.
    pub obstacles: Vec<Standing>,
    /// Where the tracks begin.
    tracks: Vec<LytModel>,
    rigs: BTreeMap<ResRef, Rig>,
}

/// Something that stands on the track.
#[derive(Debug)]
pub(crate) struct Standing {
    /// Its model.
    pub model: ResRef,
    /// Where it stands.
    pub position: Vec3,
    /// The corners of the box around what one can run into.
    pub bounds: [Vec3; 2],
    /// Its scripts, when the area file says anything about it.
    pub scripts: Option<MiniGameScripts>,
}

impl Course {
    /// Joins what the area file and the layout say. Nothing when the area has neither a race nor a turret, or when the
    /// player has nothing to ride on (K1 0x006723d0, K2 0x0083db30).
    fn new(content: &Content, files: &Files) -> Option<Self> {
        let (data, layout) = data(content)?;
        let kind = match data.kind {
            1 => RideKind::Race,
            2 => RideKind::Turret,
            _ => return None,
        };
        let rigs = models(content).into_iter().filter_map(|name| Some((name, files.rig(name)?)));
        let mut course = Self { kind, data, obstacles: Vec::new(), tracks: Vec::new(), rigs: rigs.collect() };
        // All of the layout stands there. The area file only has scripts for some, and looks for them by the name that the
        // model has in its file. Only the first of several with one name gets them (K1 0x0066bfb0, K2 0x00832eb0).
        for LytModel { model, position } in layout.map(|layout| layout.obstacles.clone()).unwrap_or_default() {
            let Some(rig) = course.rig(model) else { continue };
            let name = &rig.model().name;
            let bounds = hit::bounds(rig, BUMP).map(|corner| position + corner);
            let is_first = course.obstacles.iter().all(|other| other.model != model);
            let is_it = |named: &ResRef| is_same(content.game(), named.as_str().as_bytes(), name.as_bytes());
            let from = course.data.obstacles.iter().rfind(|from| is_first && is_it(&from.name));
            let scripts = from.map(|from| from.scripts.clone());
            course.obstacles.push(Standing { model, position, bounds, scripts });
        }
        course.tracks = layout.map(|layout| layout.tracks.clone()).unwrap_or_default();
        let player = course.data.player.as_ref()?;
        let has_camera = kind == RideKind::Race || course.rig(player.camera).is_some();
        (course.can_ride(&player.follower) && has_camera).then_some(course)
    }

    /// Whether the files have a track and a model for somebody.
    pub fn can_ride(&self, rider: &Follower) -> bool {
        self.rigs.contains_key(&rider.track) && rider.models.iter().any(|body| self.rigs.contains_key(&body.model))
    }

    /// A model with its clips.
    pub fn rig(&self, model: ResRef) -> Option<&Rig> {
        self.rigs.get(&model)
    }

    /// The name that a model has in its file. The original's files have capital letters there.
    pub fn name(&self, model: ResRef) -> Option<&str> {
        self.rig(model).map(|rig| rig.model().name.as_ref())
    }

    /// Where a track begins.
    pub fn track(&self, name: ResRef) -> Vec3 {
        self.tracks.iter().find(|track| track.model == name).map_or(Vec3::ZERO, |track| track.position)
    }

    /// How fast steering gets at most, in metres or degrees per second.
    pub fn movement(&self) -> f32 {
        match self.data.movement_per_second {
            speed if speed > 0.0 => speed,
            _ if self.kind == RideKind::Race => 6.0,
            _ => 90.0,
        }
    }

    /// How many there are that scripts can name: the player, the enemies and the obstacles, in this order.
    pub fn count(&self) -> usize {
        1 + self.data.enemies.len() + self.obstacles.len()
    }

    /// What the area file says about the player or an enemy, by its place in that order.
    pub fn rider(&self, place: usize) -> Option<&Follower> {
        match place.checked_sub(1) {
            None => self.data.player.as_ref().map(|player| &player.follower),
            Some(enemy) => self.data.enemies.get(enemy).map(|enemy| &enemy.follower),
        }
    }

    /// What the files say about an obstacle, by its place in that order.
    pub fn obstacle(&self, place: usize) -> Option<&Standing> {
        self.obstacles.get(place.checked_sub(1 + self.data.enemies.len())?)
    }

    /// The scripts of somebody or something, by its place in that order.
    pub fn scripts(&self, place: usize) -> Option<&MiniGameScripts> {
        match self.rider(place) {
            Some(rider) => Some(&rider.scripts),
            None => self.obstacle(place)?.scripts.as_ref(),
        }
    }

    /// Whether an enemy is something to ride through, such as a pad that makes the player faster.
    pub fn is_trigger(&self, place: usize) -> bool {
        let enemy = place.checked_sub(1).and_then(|enemy| self.data.enemies.get(enemy));
        enemy.is_some_and(|enemy| enemy.is_trigger)
    }
}

/// What the area file of the module says about its race or its turret, and the layout.
fn data(content: &Content) -> Option<(MiniGame, Option<&Lyt>)> {
    let area = module::area_name(content)?;
    let data = content.get::<Are>(ResId::new(area, ResType::ARE))?.minigame.clone()?;
    Some((data, content.get(ResId::new(area, ResType::LYT))))
}

/// The models that the race or the turret of the module's area needs.
fn models(content: &Content) -> Vec<ResRef> {
    fn of(rider: &Follower) -> impl Iterator<Item = ResRef> {
        let bodies = rider.models.iter().map(|body| body.model);
        let guns = rider.guns.iter().flat_map(|gun| [Some(gun.model), gun.bullet.as_ref().map(|bullet| bullet.model)]);
        bodies.chain([rider.track]).chain(guns.flatten())
    }
    let Some((data, layout)) = data(content) else { return Vec::new() };
    let player = data.player.iter().flat_map(|player| of(&player.follower).chain([player.camera]));
    let enemies = data.enemies.iter().flat_map(|enemy| of(&enemy.follower));
    let obstacles = layout.into_iter().flat_map(|layout| &layout.obstacles).map(|obstacle| obstacle.model);
    player.chain(enemies).chain(obstacles).filter(|model| !model.is_empty()).collect()
}
