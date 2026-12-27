use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton};
use ke_assets::{Assets, Hold, MeshKind, Model, Priority, Shape, ShapePart, Texture};
use ke_formats::ResRef;
use ke_formats::model::{EmitterFlags, ModelClass, NodeKind, Property};
use ke_math::{Affine3, Vec3};

use super::sights::motion;
use super::{
    Blade, Flares, Gust, MOST_STEPS, Obstacle, Placement, QuadList, Source, SourceInput, SourceShow, Surroundings,
    View, draw_sources,
};
use crate::scene::{Extra, ExtraId, Figure, FigureId, Seat};

/// The models of a world or a stage, and how far time has come there.
#[derive(Debug, Default)]
pub(super) struct Carriers {
    pub(super) all: BTreeMap<FigureId, Carrier>,
    /// The last step that has gone by.
    step: Option<u64>,
    /// How far the moment of the frame is on the way from the step before to that one.
    pub(super) share: f32,
}

/// A model, and what moves on it.
#[derive(Debug)]
pub(super) struct Carrier {
    skeleton: Arc<Skeleton>,
    source: Option<Source>,
    pub(super) lamps: Vec<Lamp>,
    blades: Vec<Saber>,
    /// Keeps the textures of the particles and flares loaded.
    _textures: Vec<Hold<Texture>>,
    /// Its triangles, once something can bounce off them or be hidden by them.
    pub(super) shape: Option<Hold<Shape>>,
    pub(super) solid: Solid,
    /// Where the model is at the moment of the frame.
    pub(super) place: Affine3,
    scale: f32,
    opacity: f32,
    /// Whether the room it stands in isn't hidden.
    is_shown: bool,
    /// Whether its figure is in the picture's list. The others go.
    is_there: bool,
}

/// A light with flares.
#[derive(Debug)]
pub(super) struct Lamp {
    node: usize,
    flares: Flares,
    /// Where it was after the step before and the last one. Nothing before the first.
    places: Option<[Vec3; 2]>,
    /// Its own colour. The multiplier that rooms see it with doesn't count here (K1 0x00457ec0).
    color: Vec3,
}

/// The blade of a lightsaber.
#[derive(Debug)]
struct Saber {
    model: Arc<Model>,
    /// Its mesh, by its place in the model.
    mesh: usize,
    /// Where it was after the last three steps, from old to new.
    places: [Option<Affine3>; 3],
    /// Where it is at the moment of the frame.
    now: Affine3,
}

/// What rays hit of a model.
#[derive(Debug)]
pub(super) enum Solid {
    /// It isn't loaded yet, or nobody asked for it.
    Unknown,
    /// It is a room, and among the surfaces of the area.
    Room,
    Object(Obstacle),
}

impl Carriers {
    /// Keeps what moves on the figures that are still there, and begins with it on new ones. `shows` knows which can be
    /// seen.
    pub(super) fn take_over(
        &mut self,
        figures: &[&Figure],
        moment: Moment,
        assets: &Assets,
        shows: impl Fn(&Figure) -> bool,
    ) {
        self.all.values_mut().for_each(|carrier| carrier.is_there = false);
        for figure in figures {
            let Some(skeleton) = figure.skeleton() else { continue };
            let new = || Carrier::new(figure, skeleton, assets);
            let carrier = self.all.entry(figure.id()).or_insert_with(new);
            if !Arc::ptr_eq(&carrier.skeleton, skeleton) {
                *carrier = new();
            }
            carrier.follow(figure, moment);
            carrier.is_shown = shows(figure);
            carrier.is_there = true;
        }
        self.all.retain(|_, carrier| carrier.is_there);
    }

    /// The steps that have to go by up to the one after the frame, `now`. The frame is at `share` of the way there.
    pub(super) fn go_to(&mut self, now: u64, share: f32) -> RangeInclusive<u64> {
        self.share = share;
        // Nothing has gone by before the first frame, but what it shows has to begin.
        let steps = self.step.map_or(1, |last| now.saturating_sub(last)).min(MOST_STEPS);
        self.step = Some(now);
        (now + 1).saturating_sub(steps)..=now
    }

    /// The models that emitters throw, for a frame that lies `fraction` of the way to the step `now`. What has gone by of
    /// that step isn't known yet.
    pub(super) fn thrown(&self, now: u64, fraction: f32) -> impl Iterator<Item = Extra> {
        let last = self.step.unwrap_or(now);
        let share = if now > last { 1.0 + fraction } else { fraction };
        let all = self.all.iter().filter(|(_, carrier)| carrier.is_shown);
        let sources = all.filter_map(|(id, carrier)| Some((*id, carrier.source.as_ref()?)));
        sources.flat_map(move |(id, source)| {
            source.pieces(share).map(move |(model, node, piece)| Extra {
                id: ExtraId::Thrown(id, node, piece.number),
                model,
                seat: Seat::Flies(piece.places),
                motions: ResRef::new("impact")
                    .map(|clip| motion(clip, last - piece.steps, false, 0.0))
                    .into_iter()
                    .collect(),
                aim: None,
            })
        })
    }

    /// Adds particles and bolts to a list, also those of `others`, then the blades of lightsabers, and lens flares last
    /// (K1 0x004514f0).
    pub(super) fn draw<'a>(&'a self, others: impl Iterator<Item = SourceShow<'a>>, view: &View, list: &mut QuadList) {
        let sources = self.all.values().filter_map(|carrier| {
            let source = carrier.source.as_ref().filter(|_| carrier.is_shown)?;
            let Carrier { place, scale, opacity, .. } = *carrier;
            Some(SourceShow { source, position: place.translation, scale, opacity })
        });
        draw_sources(&sources.chain(others).collect::<Vec<_>>(), self.share, view, list);
        for (carrier, saber) in self.all.values().flat_map(|carrier| carrier.blades.iter().map(move |it| (carrier, it)))
        {
            if let Some(blade) = saber.blade(carrier, self.share) {
                blade.draw(list);
            }
        }
        for lamp in self.all.values().flat_map(|carrier| &carrier.lamps) {
            let Some([before, now]) = lamp.places else { continue };
            let light = before.lerp(now, self.share);
            lamp.flares.draw(light, lamp.color, self.share, view, list);
        }
    }
}

impl Lamp {
    /// Lets its flares come and go in a step. `hides` knows whether something stands between the eye and a place.
    pub(super) fn step(&mut self, eye: Vec3, hides: impl FnOnce(Vec3) -> bool) {
        if let Some([_, light]) = self.places {
            self.flares.step(light, eye, || hides(light));
        }
    }
}

impl Saber {
    /// The blade at the moment of the frame, unless it can't be seen.
    fn blade(&self, carrier: &Carrier, share: f32) -> Option<Blade<'_>> {
        let mesh = &self.model.meshes[self.mesh];
        let MeshKind::LightsaberBlade(shape) = &mesh.kind else { return None };
        let [earlier, before, _] = self.places;
        let before = earlier.or(before).zip(before).map(|(earlier, before)| {
            let [from, to] = [earlier, before].map(Placement::from);
            Affine3::from_rotation_translation(from.turn.slerp(to.turn, share), from.position.lerp(to.position, share))
        });
        (carrier.is_shown && carrier.opacity > 0.0).then_some(Blade {
            shape,
            texture: mesh.material.texture.unwrap_or_default(),
            has_fog: carrier.skeleton.model().fog,
            now: self.now,
            before,
        })
    }
}

impl Carrier {
    /// The skeleton of its model.
    pub(super) fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    fn new(figure: &Figure, skeleton: &Arc<Skeleton>, assets: &Assets) -> Self {
        let source = Source::new(skeleton, figure.id().seed());
        let lamps = skeleton.model().nodes.iter().enumerate().filter_map(|(node, it)| {
            let NodeKind::Light(light) = &it.kind else { return None };
            Some(Lamp { node, flares: Flares::new(light)?, places: None, color: Vec3::ZERO })
        });
        let lamps: Vec<Lamp> = lamps.collect();
        let textures = source.iter().flat_map(Source::emitters).filter_map(|emitter| emitter.node().texture);
        let textures = textures.chain(lamps.iter().flat_map(|lamp| lamp.flares.textures()));
        let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
        let blades = figure.loaded().into_iter().flat_map(|(model, _)| {
            let meshes = model.asset.meshes.iter().enumerate();
            let blades = meshes.filter(|(_, mesh)| matches!(mesh.kind, MeshKind::LightsaberBlade(_)));
            blades.map(|(mesh, _)| Saber {
                model: Arc::clone(&model.asset),
                mesh,
                places: [None; 3],
                now: Affine3::IDENTITY,
            })
        });
        Self {
            skeleton: Arc::clone(skeleton),
            _textures: textures.map(hold).collect(),
            source,
            lamps,
            blades: blades.collect(),
            shape: None,
            solid: Solid::Unknown,
            place: Affine3::IDENTITY,
            scale: 1.0,
            opacity: 1.0,
            is_shown: true,
            is_there: true,
        }
    }

    /// Takes over how the model is at the moment of the frame.
    fn follow(&mut self, figure: &Figure, moment: Moment) {
        (self.place, self.scale, self.opacity) = (figure.place(), figure.scale(), figure.opacity());
        if !self.blades.is_empty() {
            let nodes = self.nodes(figure.plays(), moment);
            for blade in &mut self.blades {
                blade.now = self.place * nodes[blade.model.meshes[blade.mesh].node as usize];
            }
        }
    }

    /// Whether something on it bounces off rooms, or can be hidden.
    pub(super) fn needs_shapes(&self) -> bool {
        let mut emitters = self.source.iter().flat_map(Source::emitters);
        !self.lamps.is_empty() || emitters.any(|emitter| emitter.node().flags.contains(EmitterFlags::BOUNCE))
    }

    /// Where the nodes are in the space of the model.
    pub(super) fn nodes(&self, plays: &[Play], moment: Moment) -> Vec<Affine3> {
        let mut nodes = vec![Affine3::IDENTITY; self.skeleton.model().nodes.len()];
        Pose::new(&self.skeleton, plays, None, moment).places(&mut nodes);
        nodes
    }

    /// The faces of a room's walkmesh in the world. What is drawn of a room stops nothing, such as the sky in front of the
    /// sun: the original asks it only for clicks and for its camera (K1 0x0046b4c0, as long as 0x007fbf4c is 0).
    pub(super) fn faces(&self, shape: &Shape) -> Vec<Vec<[Vec3; 3]>> {
        /// The row of `surfacemat.2da` for triggers, which let everything through (K1 0x00457ec0).
        const TRIGGER: u32 = 30;
        let nodes = self.nodes(&[], Moment::default());
        let part = |part: &ShapePart| {
            let ground = part.ground.as_ref()?;
            let place = self.place * nodes.get(part.node as usize).copied().unwrap_or(Affine3::IDENTITY);
            let positions: Vec<Vec3> = part.positions.iter().map(|at| place.transform_point3(*at)).collect();
            let faces = part.triangles.iter().zip(&ground.surfaces).filter(|(_, surface)| **surface != TRIGGER);
            Some(faces.map(|(corners, _)| corners.map(|vertex| positions[usize::from(vertex)])).collect())
        };
        shape.parts.iter().filter_map(part).collect()
    }

    /// Lets a step go by. The model is at `place` at its end, and its beams go to `aim` if they were aimed at something.
    pub(super) fn step(
        &mut self,
        plays: &[Play],
        step: u64,
        place: Affine3,
        aim: Option<Placement>,
        around: &Surroundings<'_>,
        gusts: &mut Vec<Gust>,
    ) {
        if self.source.is_none() && self.lamps.is_empty() && self.blades.is_empty() {
            return;
        }
        let moment = Moment { step, fraction: 0.0 };
        let mut nodes = self.nodes(plays, moment);
        nodes.iter_mut().for_each(|node| *node = place * *node);
        for blade in &mut self.blades {
            let now = nodes[blade.model.meshes[blade.mesh].node as usize];
            blade.places = [blade.places[1], blade.places[2], Some(now)];
        }
        let pose = Pose::new(&self.skeleton, plays, None, moment);
        for lamp in &mut self.lamps {
            let now = nodes[lamp.node].translation;
            lamp.places = Some([lamp.places.map_or(now, |[_, last]| last), now]);
            lamp.color = pose.vector(lamp.node, Property::LIGHT_COLOR, Vec3::ZERO);
        }
        if let Some(source) = &mut self.source {
            if !self.is_shown {
                return source.wait();
            }
            let mut events = plays.iter().flat_map(|play| self.skeleton.events(play, step));
            let detonates = events.any(|event| event.name.eq_ignore_ascii_case("detonate"));
            let input = SourceInput {
                pose: &pose,
                nodes: &nodes,
                place,
                scale: self.scale,
                detonates,
                is_effect: self.skeleton.model().class == ModelClass::Effect,
                target: aim,
            };
            source.step(&input, around, gusts);
        }
    }

    /// Whether this object stands between the camera and a light.
    pub(super) fn hides(&self, eye: Vec3, light: Vec3, figure: &Figure, step: u64, place: &Affine3) -> bool {
        let Solid::Object(obstacle) = &self.solid else { return false };
        Obstacle::hides(self.skeleton.model().class, figure.opacity())
            && obstacle.blocks(eye, light, place, || self.nodes(figure.plays(), Moment { step, fraction: 0.0 }))
    }
}
