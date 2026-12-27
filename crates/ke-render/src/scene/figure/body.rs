use std::ops::Range;
use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton};
use ke_assets::{Bone, MeshKind};
use ke_formats::ResRef;
use ke_formats::model::{Node, NodeKind, Property};
use ke_math::{Affine3, Vec3, Vec4};

use super::head::{Head, NECK};
use super::{FigureId, Moving, Paint, Stance};
use crate::rows::rows;
use crate::scene::Stock;
use crate::scene::lamps::{Lamp, LampId, LampShadow, Target};
use crate::scene::models::Loaded;
use crate::scene::moved::{Cloth, VertexRange};
use crate::scene::plays::Plays;

/// The loaded part of a [`Figure`](super::Figure).
#[derive(Debug)]
pub(crate) struct Body {
    model: Arc<Loaded>,
    skeleton: Arc<Skeleton>,
    plays: Plays,
    head: Option<Head>,
    /// The row of its first mesh in the table of parts. The others follow.
    first_part: u32,
    /// The row of its first mesh in the table of materials.
    first_material: u32,
    /// Whether it has materials of its own.
    is_painted: bool,
    /// The names of its meshes.
    names: Vec<MeshKey>,
    /// Where its nodes are, in the space of the model.
    nodes: Vec<Affine3>,
    /// The same after the step of the game that the frame is in, if something swings with it.
    nodes_ahead: Vec<Affine3>,
    /// The number of that step in the last frame.
    goal: Option<u64>,
    /// The nodes that move.
    moving: Range<usize>,
    /// The nodes that are lights.
    lights: Vec<usize>,
    /// For every mesh the room for its vertices, if they don't stay with the node.
    moved: Vec<Option<VertexRange>>,
    /// For every mesh that is cloth where its node was in the world after the last step.
    swung: Vec<Option<Affine3>>,
    /// Whether the nodes are where they were made.
    is_at_rest: bool,
    /// The frame that wrote its parts last.
    written: Option<u64>,
}

/// What a figure says about its body.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plan {
    /// What the model is called.
    pub(super) model: ResRef,
    pub(super) moving: Moving,
    pub(super) paint: Paint,
    /// The row of the lamps that shine on it.
    pub(super) lights: u32,
}

/// A mesh by the names of its model and its node, as content names it. Capitals don't count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MeshKey(u64);

/// A mesh of a figure that can be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) mesh: MeshKey,
    /// Its row in the table of parts.
    pub(crate) part: u32,
    /// Its row in the table of materials.
    pub(crate) material: u32,
    /// Its first meshlet, and how many there are.
    pub(crate) meshlets: [u32; 2],
}

rows! {
    /// Triangles with one material somewhere in the world: `Part` in `scene.hlsli`.
    pub(crate) struct PartRow {
        world: [Vec4; 3],
        world_before: [Vec4; 3],
        glow: Vec3,
        alpha: f32,
        tint: Vec3,
        flags: u32,
        mesh: u32,
        material: u32,
        lights: u32,
        /// Its first vertex among those that were moved.
        moved: u32,
        /// Around all of it in the world: middle and radius.
        sphere: Vec4,
    }
}

impl MeshKey {
    pub(crate) fn new(model: ResRef, node: &str) -> Self {
        // FNV-1a. With 64 bits no two meshes of the games meet.
        let bytes = model.as_str().bytes().chain(*b"/").chain(node.bytes());
        Self(bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0000_01b3)
        }))
    }
}

impl PartRow {
    /// The fog of the area doesn't cover it.
    const NO_FOG: u32 = 1;
    /// It takes all the ambient light, whatever its material says.
    const PLAIN: u32 = 2;
    /// Its moved vertices of the last frame are still there.
    const HAS_PAST: u32 = 4;
    /// It is a shield: its surface lies a little outside of where the model has it.
    const SHELL: u32 = 8;
    /// In `moved`: they stay with their node.
    const NOT_MOVED: u32 = u32::MAX;

    /// How solid it is, as far as the model and the game say it.
    pub(crate) fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Whether it hides what is behind it, as far as the model and the game say it.
    pub(crate) fn is_opaque(&self) -> bool {
        self.alpha >= 1.0
    }
}

impl Body {
    pub(super) fn new(plan: &Plan, model: Arc<Loaded>, skeleton: Arc<Skeleton>, stock: &mut Stock) -> Self {
        let nodes = &skeleton.model().nodes;
        let moving = match plan.moving {
            Moving::All => 0..nodes.len(),
            Moving::BelowRoomNode => {
                let name = format!("{}a", skeleton.model().name);
                let first = skeleton.find_node(&name).unwrap_or(nodes.len());
                // Its nodes follow, up to the first one that hangs on an earlier node.
                let below = |node: &Node| node.parent.is_some_and(|parent| parent >= first);
                first..(first + 1..nodes.len()).find(|node| !below(&nodes[*node])).unwrap_or(nodes.len())
            }
        };
        let is_painted = plan.paint != Paint::default();
        let first_material = if is_painted {
            stock.materials.add(&model.asset, &plan.paint, &stock.assets, &stock.textures)
        } else {
            model.first_material
        };
        let meshes = &model.asset.meshes;
        let moved: Vec<Option<VertexRange>> = meshes
            .iter()
            .map(|mesh| {
                let moves = matches!(mesh.kind, MeshKind::Skin(_) | MeshKind::Dangly { .. });
                moves.then(|| stock.moved.take(mesh.geometry.vertices))
            })
            .collect();
        let no_fog = if skeleton.model().fog { 0 } else { PartRow::NO_FOG };
        let shell = if plan.paint.is_shell { PartRow::SHELL } else { 0 };
        let row = |(index, mesh): (usize, &ke_assets::Mesh)| {
            let is_solid = !moving.contains(&(mesh.node as usize));
            let look = &mesh.material;
            // The original doesn't tell its solid parts apart when they have no colours of their own (K1 0x0046f410).
            let is_plain =
                is_solid && look.diffuse == Vec3::ONE && look.alpha == 1.0 && look.self_illumination == Vec3::ZERO;
            PartRow {
                world: [Vec4::ZERO; 3],
                world_before: [Vec4::ZERO; 3],
                glow: look.self_illumination,
                alpha: look.alpha,
                tint: Vec3::ONE,
                flags: no_fog | if is_plain { PartRow::PLAIN } else { 0 } | shell,
                mesh: model.first_mesh + index as u32,
                material: first_material + index as u32,
                lights: if is_solid { Stock::ROOM_LIGHTS } else { plan.lights },
                moved: moved[index].map_or(PartRow::NOT_MOVED, |range| range.first),
                sphere: Vec4::ZERO,
            }
        };
        let rows: Vec<PartRow> = meshes.iter().enumerate().map(row).collect();
        let name = |mesh: &ke_assets::Mesh| MeshKey::new(plan.model, &nodes[mesh.node as usize].name);
        let names = meshes.iter().map(name).collect();
        let is_light = |node: &usize| matches!(nodes[*node].kind, NodeKind::Light(_));
        let lights = (0..nodes.len()).filter(is_light).collect();
        Self {
            plays: Plays::default(),
            head: None,
            first_part: stock.parts.take(rows.into_iter()),
            first_material,
            is_painted,
            names,
            nodes: vec![Affine3::IDENTITY; nodes.len()],
            nodes_ahead: Vec::new(),
            goal: None,
            swung: vec![None; meshes.len()],
            moving,
            lights,
            moved,
            is_at_rest: false,
            written: None,
            model,
            skeleton,
        }
    }

    /// Gives its rows back.
    pub(super) fn leave(self, stock: &mut Stock) {
        let count = self.model.asset.meshes.len() as u32;
        stock.parts.give_back(self.first_part, count);
        if self.is_painted {
            stock.materials.remove(self.first_material, count);
        }
        self.moved.into_iter().flatten().for_each(|range| stock.moved.give_back(range));
    }

    pub(super) fn is_made_of(&self, model: &Arc<Loaded>, skeleton: &Arc<Skeleton>) -> bool {
        Arc::ptr_eq(&self.model, model) && Arc::ptr_eq(&self.skeleton, skeleton)
    }

    pub(crate) fn model(&self) -> &Loaded {
        &self.model
    }

    pub(super) fn skeleton(&self) -> &Arc<Skeleton> {
        &self.skeleton
    }

    pub(super) fn plays(&self) -> &[Play] {
        self.plays.as_slice()
    }

    /// Where its nodes are, in the space of the model.
    pub(crate) fn nodes(&self) -> &[Affine3] {
        &self.nodes
    }

    /// The same after the step of the game that the frame is in.
    pub(super) fn nodes_ahead(&self) -> &[Affine3] {
        if self.nodes_ahead.is_empty() { &self.nodes } else { &self.nodes_ahead }
    }

    pub(super) fn has_cloth(&self) -> bool {
        self.model.asset.meshes.iter().any(|mesh| matches!(mesh.kind, MeshKind::Dangly { .. }))
    }

    /// Whether clips move a node.
    pub(super) fn moves(&self, node: u32) -> bool {
        self.moving.contains(&(node as usize))
    }

    /// Whether it has a head that can follow somebody.
    pub(super) fn has_neck(&self) -> bool {
        self.skeleton.find_node(NECK).is_some()
    }

    pub(super) fn piece(&self, mesh: usize) -> Piece {
        let level = &self.model.asset.meshes[mesh].levels[0];
        Piece {
            mesh: self.names[mesh],
            part: self.first_part + mesh as u32,
            material: self.first_material + mesh as u32,
            meshlets: [level.first, level.count],
        }
    }

    /// Moves the nodes, and writes the parts that moved. `swings` says that it has cloth, or something that hangs on it.
    pub(super) fn pose(&mut self, stance: &Stance<'_>, swings: bool, stock: &mut Stock) {
        /// The most steps that cloth makes in a frame.
        const MOST_STEPS: u64 = 4;
        self.plays.set(stance.all_motions(), &self.skeleton);
        let Moment { step, fraction } = stance.moment;
        let plain =
            |step| Pose::new(&self.skeleton, self.plays.as_slice(), stance.speech, Moment { step, fraction: 0.0 });
        let goal = if fraction > 0.0 { step + 1 } else { step };
        let head = self.head.take();
        self.head = Head::follow(head, stance.gaze.as_ref(), goal, stance.place, &self.skeleton, plain);
        let look = |step, fraction| self.head.as_ref().map(|head| head.look_at(step, fraction));
        let mut pose = Pose::new(&self.skeleton, self.plays.as_slice(), stance.speech, stance.moment);
        if let Some(look) = look(step, fraction) {
            pose = pose.with_look(look);
        }
        let is_animated = !self.plays.as_slice().is_empty() || stance.speech.is_some() || self.head.is_some();
        if is_animated || !self.is_at_rest {
            pose.places(&mut self.nodes);
        }
        self.is_at_rest = !is_animated;
        // Nothing swings back when time does.
        let last = self.goal.filter(|last| *last <= goal);
        if swings && self.goal != Some(goal) {
            self.nodes_ahead.clone_from(&self.nodes);
            if is_animated && fraction > 0.0 {
                let ahead = look(goal, 0.0).into_iter().fold(plain(goal), Pose::with_look);
                ahead.places(&mut self.nodes_ahead);
            }
        }
        self.goal = Some(goal);

        let has_past = self.written.is_some_and(|frame| stock.moved.is_past(frame));
        // Where it was before a pause says nothing about its motion.
        let was_there = self.written.is_some_and(|frame| frame + 1 == stock.moved.frame());
        let scale = stance.place.matrix3.x_axis.length();
        for (index, mesh) in self.model.asset.meshes.iter().enumerate() {
            let node = mesh.node as usize;
            if self.written.is_some() && !self.moving.contains(&node) && self.moved[index].is_none() {
                continue;
            }
            let row = self.first_part + index as u32;
            let old = *stock.parts.get(row);
            let (space, sphere) = match (&mesh.kind, self.moved[index]) {
                (MeshKind::Skin(bones), Some(vertices)) => {
                    let place = |bone: &Bone| {
                        self.nodes[bone.node as usize]
                            * Affine3::from_rotation_translation(bone.rotation, bone.translation)
                    };
                    let places = bones.iter().map(place).chain([self.nodes[node]]);
                    stock.moved.move_skin(old.mesh, vertices, places);
                    (stance.place, sphere_of_skin(bones, &self.nodes))
                }
                (MeshKind::Dangly { displacement, tightness, period }, Some(vertices)) => {
                    let now = stance.ahead * self.nodes_ahead[node];
                    let before = self.swung[index].replace(now).filter(|_| last.is_some());
                    stock.moved.swing(Cloth {
                        mesh: old.mesh,
                        vertices,
                        before,
                        now,
                        steps: last.map_or(0, |last| (goal - last).min(MOST_STEPS)) as u32,
                        fraction: if fraction > 0.0 { fraction } else { 1.0 },
                        displacement: *displacement,
                        tightness: *tightness,
                        period: *period,
                    });
                    let bounds = &mesh.bounds;
                    (stance.place * self.nodes[node], bounds.center().extend(bounds.radius + displacement))
                }
                _ => (stance.place * self.nodes[node], mesh.bounds.center().extend(mesh.bounds.radius)),
            };
            let world = space.to_rows().map(Vec4::from_array);
            let size = if matches!(mesh.kind, MeshKind::Skin(_)) { scale } else { largest_axis(&space) };
            let (mut alpha, mut glow) = (mesh.material.alpha, mesh.material.self_illumination);
            if is_animated {
                alpha = pose.scalar(node, Property::ALPHA, alpha);
                glow = pose.vector(node, Property::SELF_ILLUMINATION, glow);
            }
            let past = if has_past { PartRow::HAS_PAST } else { 0 };
            stock.parts.set(
                row,
                PartRow {
                    world,
                    world_before: if was_there { old.world } else { world },
                    glow: glow + stance.shade.glow,
                    alpha: alpha * stance.shade.opacity,
                    tint: stance.shade.tint,
                    flags: old.flags & !PartRow::HAS_PAST | past,
                    sphere: space.transform_point3(sphere.truncate()).extend(sphere.w * size),
                    ..old
                },
            );
        }
        self.written = Some(stock.moved.frame());
    }

    /// Adds its lights to those of the area. The lightmaps have the light of a room's own already.
    pub(super) fn add_lamps(&self, figure: FigureId, is_room: bool, moment: Moment, place: Affine3, stock: &mut Stock) {
        if self.lights.is_empty() {
            return;
        }
        let pose = Pose::new(&self.skeleton, self.plays.as_slice(), None, moment);
        for node in &self.lights {
            let NodeKind::Light(light) = &self.skeleton.model().nodes[*node].kind else { continue };
            let target = match light.dynamic {
                0 if !light.affect_dynamic => continue,
                0 => Target::ObjectsAtLast,
                1 => Target::Everything,
                _ => Target::Objects,
            };
            let radius = pose.scalar(*node, Property::LIGHT_RADIUS, 5.0);
            let shadow_radius = pose.scalar(*node, Property::LIGHT_SHADOW_RADIUS, 0.0);
            stock.lamps.push(Lamp {
                id: LampId(figure.seed(), *node as u32),
                position: place.transform_point3(self.nodes[*node].translation),
                color: pose.vector(*node, Property::LIGHT_COLOR, Vec3::ONE),
                strength: pose.scalar(*node, Property::LIGHT_MULTIPLIER, 1.0),
                radius,
                priority: light.priority,
                target,
                is_ambient: light.ambient_only,
                fades: light.fading,
                is_baked: is_room,
                shadow: light.shadow.then_some(LampShadow {
                    reach: if shadow_radius > 0.0 { shadow_radius } else { radius },
                    lift: pose.scalar(*node, Property::LIGHT_VERTICAL_DISPLACEMENT, 0.0),
                }),
            });
        }
    }
}

/// How much a move makes things larger, at most.
fn largest_axis(place: &Affine3) -> f32 {
    place.matrix3.to_cols().map(|axis| axis.length_squared()).into_iter().fold(0.0, f32::max).sqrt()
}

/// A sphere around a skin in the space of the model: middle and radius. The boxes of all bones hold the whole skin.
fn sphere_of_skin(bones: &[Bone], nodes: &[Affine3]) -> Vec4 {
    let middle = |bone: &Bone| nodes[bone.node as usize].transform_point3(bone.bounds.center());
    let center = bones.iter().map(middle).sum::<Vec3>() / bones.len().max(1) as f32;
    let reach =
        |bone: &Bone| middle(bone).distance(center) + bone.bounds.radius * largest_axis(&nodes[bone.node as usize]);
    center.extend(bones.iter().map(reach).fold(0.0, f32::max))
}
