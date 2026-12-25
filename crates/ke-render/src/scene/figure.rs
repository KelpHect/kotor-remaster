use std::ops::Range;
use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton, attach};
use ke_assets::{Handle, Hold, MeshKind, Model, Priority, Rig, Texture};
use ke_formats::ResRef;
use ke_formats::model::{ModelClass, NodeKind, Property};
use ke_frame::{Attachment, Motion};
use ke_math::{Affine3, Vec3, Vec4};

use super::Stock;
use super::lamps::{Lamp, LampId, LightsRow, Shine, Target};
use super::materials::Paint;
use super::models::Loaded;
use super::plays::Plays;
use crate::rows::rows;

/// A model that stands in the world, with what hangs on it. Every mesh has a row in the table of parts.
#[derive(Debug)]
pub(crate) struct Figure {
    id: FigureId,
    dress: Dress,
    model: Hold<Model>,
    rig: Handle<Rig>,
    /// What takes the place of the model's own look, and what keeps it loaded.
    paint: Paint,
    _paints: [Option<Hold<Texture>>; 2],
    /// The model whose clips are searched before its own.
    clips_of: Option<Hold<Rig>>,
    /// What there is of it on the graphics card, once it is loaded.
    body: Option<Body>,
    /// Which nodes move. The others belong to the solid part of a room, which stays as it was made.
    moving: Moving,
    place: Affine3,
    look: Look,
    /// Its row in the table of lights.
    lights: u32,
    shine: Shine,
    children: Vec<Child>,
}

/// Names a figure for as long as the program runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct FigureId(u32);

/// What a figure is made of. With anything else it is another figure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Dress {
    pub(crate) model: ResRef,
    /// The texture that takes the place of the model's own.
    pub(crate) texture: Option<ResRef>,
    /// What all of it reflects, whatever its textures say.
    pub(crate) environment: Option<ResRef>,
    /// The model whose clips are searched before its own.
    pub(crate) clips_of: Option<ResRef>,
}

/// How a figure is at the moment of a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stance<'a> {
    pub(crate) place: Affine3,
    pub(crate) moment: Moment,
    pub(crate) look: Look,
    /// The clips of its own.
    pub(crate) motions: &'a [Motion],
    /// Those of the body it hangs on, if it follows them.
    pub(crate) followed: &'a [Motion],
}

/// What a figure looks like as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// 0 can't be seen, 1 is solid.
    pub(crate) opacity: f32,
    /// What its colours are multiplied with.
    pub(crate) tint: Vec3,
    /// What is added to the light it gives off.
    pub(crate) glow: Vec3,
}

/// The part of a figure that clips move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moving {
    All,
    /// Of a room only what hangs below the node with the model's name and an `a` (K1 0x00456f30).
    BelowRoomNode,
}

/// Another figure that hangs on a node.
#[derive(Debug)]
struct Child {
    from: Origin,
    /// The node, once the owner is loaded and has one.
    node: Option<usize>,
    figure: Figure,
}

/// Where a figure that hangs on another one comes from.
#[derive(Debug)]
enum Origin {
    /// The game put it there.
    Game(Attachment),
    /// The model of its owner names it (K1 0x004448c0).
    Model(Motion),
}

/// The loaded part of a [`Figure`].
#[derive(Debug)]
struct Body {
    model: Arc<Loaded>,
    skeleton: Arc<Skeleton>,
    plays: Plays,
    /// The row of its first mesh in the table of parts. The others follow.
    first_part: u32,
    /// The row of its first mesh in the table of materials.
    first_material: u32,
    /// Whether it has materials of its own.
    is_painted: bool,
    /// Where its nodes are, in the space of the model.
    nodes: Vec<Affine3>,
    /// The nodes that move.
    moving: Range<usize>,
    /// The nodes that are lights.
    lights: Vec<usize>,
    /// Whether the nodes are where they were made.
    is_at_rest: bool,
    /// Whether nothing of it has been written yet.
    is_new: bool,
}

/// A mesh of a figure that can be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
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
    }
}

impl FigureId {
    #[cfg(test)]
    pub(crate) fn for_tests(number: u32) -> Self {
        Self(number)
    }

    /// A number to begin random numbers with, another one for every figure.
    pub(crate) fn seed(self) -> u32 {
        self.0
    }
}

impl PartRow {
    /// Whether it hides what is behind it, as far as the model and the game say it.
    pub(crate) fn is_opaque(&self) -> bool {
        self.alpha >= 1.0
    }

    pub(crate) fn has_fog(&self) -> bool {
        self.flags & Self::NO_FOG == 0
    }

    /// The fog of the area doesn't cover it.
    const NO_FOG: u32 = 1;
    /// It takes all the ambient light, whatever its material says.
    const PLAIN: u32 = 2;
}

impl Look {
    /// As the model was made.
    pub(crate) const PLAIN: Self = Self { opacity: 1.0, tint: Vec3::ONE, glow: Vec3::ZERO };
}

impl Stance<'_> {
    /// The clips in the order in which they are applied: first those that move the whole body.
    fn all_motions(&self) -> impl Iterator<Item = &Motion> + Clone {
        let all = self.followed.iter().chain(self.motions);
        all.clone().filter(|motion| !motion.overlay).chain(all.filter(|motion| motion.overlay))
    }
}

impl Child {
    /// Whether it is this thing, though it may move in another way now.
    fn is(&self, attachment: &Attachment) -> bool {
        let look = |worn: &Attachment| (worn.model, worn.node, worn.texture);
        matches!(&self.from, Origin::Game(worn) if look(worn) == look(attachment))
    }
}

impl Figure {
    /// A thing in an area.
    pub(crate) fn new(dress: Dress, stock: &mut Stock) -> Self {
        Self::with(dress, Moving::All, stock)
    }

    /// A room.
    pub(crate) fn room(model: ResRef, stock: &mut Stock) -> Self {
        Self::with(Dress { model, ..Dress::default() }, Moving::BelowRoomNode, stock)
    }

    fn with(dress: Dress, moving: Moving, stock: &mut Stock) -> Self {
        stock.figures += 1;
        let assets = &stock.assets;
        let model = dress.model.as_str();
        let texture = |name: Option<ResRef>| name.map(|name| assets.handle(name.as_str()));
        let paint = Paint { texture: texture(dress.texture), environment: texture(dress.environment) };
        Self {
            id: FigureId(stock.figures),
            dress,
            model: assets.hold(assets.handle(model), Priority::Now),
            rig: assets.handle(model),
            paint,
            _paints: [paint.texture, paint.environment].map(|it| it.map(|it| assets.hold(it, Priority::Now))),
            clips_of: dress.clips_of.map(|name| assets.hold(assets.handle(name.as_str()), Priority::Now)),
            body: None,
            moving,
            place: Affine3::IDENTITY,
            look: Look::PLAIN,
            lights: stock.lights.take([LightsRow::ambient(Vec3::ZERO)].into_iter()),
            shine: Shine::default(),
            children: Vec::new(),
        }
    }

    pub(crate) fn dress(&self) -> &Dress {
        &self.dress
    }

    /// Hangs on it what the game wants there, and takes the rest off.
    pub(crate) fn wear(&mut self, attachments: &[Attachment], stock: &mut Stock) {
        self.children.retain_mut(|child| {
            let stays = matches!(child.from, Origin::Model(_)) || attachments.iter().any(|worn| child.is(worn));
            if !stays {
                child.figure.leave(stock);
            }
            stays
        });
        for attachment in attachments {
            match self.children.iter_mut().find(|child| child.is(attachment)) {
                Some(child) => child.from = Origin::Game(attachment.clone()),
                None => {
                    let dress = Dress { model: attachment.model, texture: attachment.texture, ..Dress::default() };
                    let node = self.body.as_ref().and_then(|body| body.skeleton.find_node(attachment.node));
                    let figure = Self::new(dress, stock);
                    self.children.push(Child { from: Origin::Game(attachment.clone()), node, figure });
                }
            }
        }
    }

    /// Takes in that models were loaded, changed or went away.
    pub(crate) fn update(&mut self, stock: &mut Stock) {
        let clips_of = self.clips_of.as_ref().map(Hold::handle);
        let skeleton = stock.rigs.get(self.rig, clips_of, &stock.assets);
        let there = stock.models.get(self.model.handle()).cloned().zip(skeleton);
        let is_known = match (&self.body, &there) {
            (Some(body), Some((model, skeleton))) => {
                Arc::ptr_eq(&body.model, model) && Arc::ptr_eq(&body.skeleton, skeleton)
            }
            (body, there) => body.is_none() && there.is_none(),
        };
        if !is_known {
            self.leave_body(stock);
            self.body = there.map(|(model, skeleton)| Body::new(self, model, skeleton, stock));
            self.add_children_of_model(stock);
        }
        self.children.iter_mut().for_each(|child| child.figure.update(stock));
    }

    /// Finds the nodes that things hang on, and makes the figures that the model itself wants there.
    fn add_children_of_model(&mut self, stock: &mut Stock) {
        let Some(body) = &self.body else { return };
        for child in &mut self.children {
            if let Origin::Game(attachment) = &child.from {
                child.node = body.skeleton.find_node(attachment.node);
            }
        }
        let nodes = body.skeleton.clone();
        for (node, model) in nodes.model().nodes.iter().enumerate().filter_map(|(node, it)| match &it.kind {
            NodeKind::Reference(reference) => Some((node, reference.model?)),
            _ => None,
        }) {
            let figure = Self::new(Dress { model, ..Dress::default() }, stock);
            // Any number will do that is another one for the next figure.
            let chance = figure.id.seed().wrapping_mul(0x9e37_79b9);
            let motion = Motion {
                clip: ResRef::new("default").unwrap_or_default(),
                since: stock.step,
                from: (chance >> 16) as f32 % 100.0 * 0.01,
                speed: 0.95 + (chance >> 8 & 0xff) as f32 % 100.0 * 0.001,
                looping: true,
                overlay: false,
                blend: 0.0,
                weight: 0.0,
                fade: None,
                cut: None,
            };
            self.children.push(Child { from: Origin::Model(motion), node: Some(node), figure });
        }
    }

    /// Brings it and everything that hangs on it to the moment of a frame. Has to be called for every one, so that it knows
    /// where it was in the last.
    pub(crate) fn pose(&mut self, stance: &Stance<'_>, stock: &mut Stock) {
        self.place = stance.place;
        self.look = stance.look;
        let Some(body) = &mut self.body else { return };
        body.plays.set(stance.all_motions(), &body.skeleton);
        body.pose(stance.moment, stance.place, stance.look, stock);
        body.add_lamps(self.id, stance.moment, stance.place, stock);
        for child in &mut self.children {
            // Without its node it isn't in the world.
            let Some(node) = child.node else { continue };
            let (motions, followed) = match &child.from {
                Origin::Game(worn) => (&worn.motions[..], if worn.follows { stance.motions } else { &[] }),
                Origin::Model(motion) => (std::slice::from_ref(motion), &[][..]),
            };
            let look = Look { opacity: stance.look.opacity, ..Look::PLAIN };
            let place = attach(&(stance.place * body.nodes[node]));
            child.figure.pose(&Stance { place, moment: stance.moment, look, motions, followed }, stock);
        }
    }

    /// Lets the lamps shine on it.
    pub(crate) fn light(&mut self, lamps: &[Lamp], ambient: Vec3, seconds: f32, stock: &mut Stock) {
        let row = self.shine.on_object(self.place.translation, lamps, ambient, seconds);
        stock.lights.set(self.lights, row);
        self.children.iter_mut().for_each(|child| child.figure.light(lamps, ambient, seconds, stock));
    }

    /// Gives all its rows back.
    pub(crate) fn leave(&mut self, stock: &mut Stock) {
        self.leave_body(stock);
        self.children.drain(..).for_each(|mut child| child.figure.leave(stock));
        stock.lights.give_back(self.lights, 1);
    }

    fn leave_body(&mut self, stock: &mut Stock) {
        self.children.retain_mut(|child| {
            let stays = matches!(child.from, Origin::Game(_));
            if !stays {
                child.figure.leave(stock);
            }
            stays
        });
        if let Some(body) = self.body.take() {
            let count = body.model.asset.meshes.len() as u32;
            stock.parts.give_back(body.first_part, count);
            if body.is_painted {
                stock.materials.remove(body.first_material, count);
            }
        }
    }

    /// Calls `visit` with it and everything that hangs on it.
    pub(crate) fn each<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        visit(self);
        self.each_child(visit);
    }

    /// Calls `visit` with everything that hangs on it.
    pub(crate) fn each_child<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        self.children.iter().filter(|child| child.node.is_some()).for_each(|child| child.figure.each(visit));
    }

    /// Calls `visit` with it and everything that hangs on it, and where each of them is in a whole step of the game. It is
    /// itself at `place` then.
    pub(crate) fn each_in<'a>(&'a self, step: u64, place: Affine3, visit: &mut impl FnMut(&'a Self, Affine3)) {
        visit(self, place);
        let Some(body) = self.body.as_ref().filter(|_| !self.children.is_empty()) else { return };
        let mut nodes = vec![Affine3::IDENTITY; body.nodes.len()];
        Pose::new(&body.skeleton, body.plays.as_slice(), None, Moment { step, fraction: 0.0 }).places(&mut nodes);
        for child in &self.children {
            let Some(node) = child.node else { continue };
            child.figure.each_in(step, attach(&(place * nodes[node])), visit);
        }
    }

    pub(crate) fn id(&self) -> FigureId {
        self.id
    }

    /// Its nodes and clips, once they are loaded.
    pub(crate) fn skeleton(&self) -> Option<&Arc<Skeleton>> {
        self.body.as_ref().map(|body| &body.skeleton)
    }

    /// The clips that move it.
    pub(crate) fn plays(&self) -> &[Play] {
        self.body.as_ref().map_or(&[], |body| body.plays.as_slice())
    }

    /// Where it is at the moment of the frame.
    pub(crate) fn place(&self) -> Affine3 {
        self.place
    }

    /// How much larger it is than made.
    pub(crate) fn scale(&self) -> f32 {
        self.place.matrix3.x_axis.length()
    }

    pub(crate) fn opacity(&self) -> f32 {
        self.look.opacity
    }

    pub(crate) fn class(&self) -> ModelClass {
        self.body.as_ref().map_or(ModelClass::Other, |body| body.skeleton.model().class)
    }

    /// The middle of its box.
    pub(crate) fn middle(&self) -> Vec3 {
        let middle = self.body.as_ref().map_or(Vec3::ZERO, |body| body.model.asset.bounds.center());
        self.place.transform_point3(middle)
    }

    /// The model on the graphics card and its nodes, once they are loaded.
    pub(crate) fn loaded(&self) -> Option<(&Loaded, &Skeleton)> {
        self.body.as_ref().map(|body| (&*body.model, &*body.skeleton))
    }

    /// The meshes that move and can be seen, in the order in which the original draws them: that of the nodes (K1
    /// 0x00473ea0).
    pub(crate) fn moving_pieces<'a>(&'a self, stock: &'a Stock) -> impl Iterator<Item = Piece> + 'a {
        let is_seen = |piece: &Piece| stock.parts.get(piece.part).alpha > LEAST_ALPHA;
        self.pieces(true).map(|(_, piece)| piece).filter(is_seen)
    }

    /// The meshes of a room that stay as they were made, each with its place in the model.
    pub(crate) fn solid_pieces(&self) -> impl Iterator<Item = (usize, Piece)> + '_ {
        self.pieces(false)
    }

    /// The blades of lightsabers aren't among them, because their trails change their form.
    fn pieces(&self, moving: bool) -> impl Iterator<Item = (usize, Piece)> + '_ {
        self.body.iter().flat_map(move |body| {
            let meshes = body.model.asset.meshes.iter().enumerate();
            let wanted = move |mesh: &ke_assets::Mesh| {
                body.moving.contains(&(mesh.node as usize)) == moving
                    && !matches!(mesh.kind, MeshKind::LightsaberBlade(_))
            };
            meshes.filter(move |(_, mesh)| wanted(mesh)).map(move |(index, mesh)| {
                let level = &mesh.levels[0];
                let piece = Piece {
                    part: body.first_part + index as u32,
                    material: body.first_material + index as u32,
                    meshlets: [level.first, level.count],
                };
                (index, piece)
            })
        })
    }
}

/// Meshes with no more alpha than this aren't drawn (K1 0x0046ee40).
const LEAST_ALPHA: f32 = 0.001;

impl Body {
    fn new(figure: &Figure, model: Arc<Loaded>, skeleton: Arc<Skeleton>, stock: &mut Stock) -> Self {
        let nodes = &skeleton.model().nodes;
        let moving = match figure.moving {
            Moving::All => 0..nodes.len(),
            Moving::BelowRoomNode => {
                let name = format!("{}a", skeleton.model().name);
                let first = skeleton.find_node(&name).unwrap_or(nodes.len());
                // Its nodes follow, up to the first one that hangs on an earlier node.
                let below = |node: &ke_formats::model::Node| node.parent.is_some_and(|parent| parent >= first);
                first..(first + 1..nodes.len()).find(|node| !below(&nodes[*node])).unwrap_or(nodes.len())
            }
        };
        let is_painted = figure.paint != Paint::default();
        let first_material = if is_painted {
            stock.materials.add(&model.asset, &figure.paint, &stock.assets, &stock.textures)
        } else {
            model.first_material
        };
        let no_fog = if skeleton.model().fog { 0 } else { PartRow::NO_FOG };
        let rows: Vec<PartRow> = model
            .asset
            .meshes
            .iter()
            .enumerate()
            .map(|(index, mesh)| {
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
                    flags: no_fog | if is_plain { PartRow::PLAIN } else { 0 },
                    mesh: model.first_mesh + index as u32,
                    material: first_material + index as u32,
                    lights: if is_solid { Stock::ROOM_LIGHTS } else { figure.lights },
                }
            })
            .collect();
        let is_light = |node: &usize| matches!(nodes[*node].kind, NodeKind::Light(_));
        let lights = (0..nodes.len()).filter(is_light).collect();
        Self {
            plays: Plays::default(),
            first_part: stock.parts.take(rows.into_iter()),
            first_material,
            is_painted,
            nodes: vec![Affine3::IDENTITY; nodes.len()],
            moving,
            lights,
            is_at_rest: false,
            is_new: true,
            model,
            skeleton,
        }
    }

    /// Moves the nodes, and writes the parts that moved.
    fn pose(&mut self, moment: Moment, place: Affine3, look: Look, stock: &mut Stock) {
        let pose = Pose::new(&self.skeleton, self.plays.as_slice(), None, moment);
        let is_animated = !self.plays.as_slice().is_empty();
        if is_animated || !self.is_at_rest {
            pose.places(&mut self.nodes);
        }
        self.is_at_rest = !is_animated;
        for (row, mesh) in (self.first_part..).zip(&self.model.asset.meshes) {
            let node = mesh.node as usize;
            if !self.is_new && !self.moving.contains(&node) {
                continue;
            }
            let world = (place * self.nodes[node]).to_rows().map(Vec4::from_array);
            let old = *stock.parts.get(row);
            let (mut alpha, mut glow) = (mesh.material.alpha, mesh.material.self_illumination);
            if is_animated {
                alpha = pose.scalar(node, Property::ALPHA, alpha);
                glow = pose.vector(node, Property::SELF_ILLUMINATION, glow);
            }
            stock.parts.set(
                row,
                PartRow {
                    world,
                    world_before: if self.is_new { world } else { old.world },
                    glow: glow + look.glow,
                    alpha: alpha * look.opacity,
                    tint: look.tint,
                    ..old
                },
            );
        }
        self.is_new = false;
    }

    /// Adds its lights to those of the area.
    fn add_lamps(&self, figure: FigureId, moment: Moment, place: Affine3, stock: &mut Stock) {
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
            stock.lamps.push(Lamp {
                id: LampId(figure.seed(), *node as u32),
                position: place.transform_point3(self.nodes[*node].translation),
                color: pose.vector(*node, Property::LIGHT_COLOR, Vec3::ONE),
                strength: pose.scalar(*node, Property::LIGHT_MULTIPLIER, 1.0),
                radius: pose.scalar(*node, Property::LIGHT_RADIUS, 5.0),
                priority: light.priority,
                target,
                is_ambient: light.ambient_only,
                fades: light.fading,
            });
        }
    }
}
