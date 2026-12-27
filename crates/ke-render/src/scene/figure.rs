mod body;
mod head;

use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton, Speech, attach};
use ke_assets::{Handle, Hold, MeshKind, Model, Priority, Rig, Texture};
use ke_formats::ResRef;
use ke_formats::model::{ModelClass, NodeKind};
use ke_frame::{Attachment, Motion};
use ke_math::{Affine3, Vec3};

use super::Stock;
use super::guests::Hook;
use super::lamps::{Lamp, LightsRow, Shine};
use super::materials::Paint;
use super::models::Loaded;
use body::Plan;

pub(crate) use body::{Body, MeshKey, PartRow, Piece};
pub(crate) use head::Gaze;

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
    shade: Shade,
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
    /// Whether it is a shield around a body that looks like this: its surface lies a little outside, and only its texture
    /// is seen.
    pub(crate) is_shell: bool,
}

/// How a figure is at the moment of a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stance<'a> {
    pub(crate) place: Affine3,
    /// Where it is after the step of the game that the moment is in.
    pub(crate) ahead: Affine3,
    pub(crate) moment: Moment,
    pub(crate) shade: Shade,
    /// The clips of its own.
    pub(crate) motions: &'a [Motion],
    /// Those of the body it hangs on, if it follows them.
    pub(crate) followed: &'a [Motion],
    /// The line that it speaks.
    pub(crate) speech: Option<Speech<'a>>,
    /// Whom its head follows.
    pub(crate) gaze: Option<Gaze>,
}

/// What a figure looks like as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shade {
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

impl Shade {
    /// As the model was made.
    pub(crate) const PLAIN: Self = Self { opacity: 1.0, tint: Vec3::ONE, glow: Vec3::ZERO };
}

impl Stance<'_> {
    /// In its resting pose at a place where it stays.
    pub(crate) fn at(place: Affine3, moment: Moment) -> Self {
        Self { place, ahead: place, moment, shade: Shade::PLAIN, motions: &[], followed: &[], speech: None, gaze: None }
    }

    /// The clips in the order in which they are applied: first those that move the whole body.
    fn all_motions(&self) -> impl Iterator<Item = &Motion> + Clone {
        let all = self.followed.iter().chain(self.motions);
        all.clone().filter(|motion| !motion.overlay).chain(all.filter(|motion| motion.overlay))
    }
}

impl Child {
    /// Whether it is this thing, though it may move in another way now.
    fn is(&self, attachment: &Attachment) -> bool {
        let dress = |worn: &Attachment| (worn.model, worn.node, worn.texture, worn.environment);
        matches!(&self.from, Origin::Game(worn) if dress(worn) == dress(attachment))
    }

    /// Whether it moves with the clips of its owner, as a head does.
    fn follows(&self) -> bool {
        matches!(&self.from, Origin::Game(worn) if worn.follows)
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
        let paint = Paint {
            texture: texture(dress.texture),
            environment: texture(dress.environment),
            is_shell: dress.is_shell,
        };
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
            shade: Shade::PLAIN,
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
            let place = self.children.iter().position(|child| child.is(attachment)).unwrap_or_else(|| {
                let Attachment { model, texture, environment, .. } = *attachment;
                let node = self.body.as_ref().and_then(|body| body.skeleton().find_node(attachment.node));
                let is_shell = self.dress.is_shell;
                let figure = Self::new(Dress { model, texture, environment, clips_of: None, is_shell }, stock);
                self.children.push(Child { from: Origin::Game(attachment.clone()), node, figure });
                self.children.len() - 1
            });
            let child = &mut self.children[place];
            child.from = Origin::Game(attachment.clone());
            child.figure.wear(&attachment.attachments, stock);
        }
    }

    /// Takes in that models were loaded, changed or went away.
    pub(crate) fn update(&mut self, stock: &mut Stock) {
        let clips_of = self.clips_of.as_ref().map(Hold::handle);
        let skeleton = stock.rigs.get(self.rig, clips_of, &stock.assets);
        let there = stock.models.get(self.model.handle()).cloned().zip(skeleton);
        let is_known = match (&self.body, &there) {
            (Some(body), Some((model, skeleton))) => body.is_made_of(model, skeleton),
            (body, there) => body.is_none() && there.is_none(),
        };
        if !is_known {
            self.leave_body(stock);
            let model = self.dress.model;
            let plan = Plan { model, moving: self.moving, paint: self.paint, lights: self.lights };
            self.body = there.map(|(model, skeleton)| Body::new(&plan, model, skeleton, stock));
            self.add_children_of_model(stock);
        }
        self.children.iter_mut().for_each(|child| child.figure.update(stock));
    }

    /// Finds the nodes that things hang on, and makes the figures that the model itself wants there.
    fn add_children_of_model(&mut self, stock: &mut Stock) {
        let Some(body) = &self.body else { return };
        for child in &mut self.children {
            if let Origin::Game(attachment) = &child.from {
                child.node = body.skeleton().find_node(attachment.node);
            }
        }
        if self.dress.is_shell {
            return;
        }
        let skeleton = body.skeleton().clone();
        for (node, model) in skeleton.model().nodes.iter().enumerate().filter_map(|(node, it)| match &it.kind {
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
        self.shade = stance.shade;
        let swings = self.swings();
        let Some(body) = &mut self.body else { return };
        // The head turns, or the neck of a body that has it in one piece.
        let has_head = |child: &Child| child.follows() && child.figure.body.as_ref().is_some_and(Body::has_neck);
        let gaze = stance.gaze.filter(|_| !self.children.iter().any(has_head));
        body.pose(&Stance { gaze, ..*stance }, swings, stock);
        if !self.dress.is_shell {
            body.add_lamps(self.id, self.moving == Moving::BelowRoomNode, stance.moment, stance.place, stock);
        }
        for child in &mut self.children {
            // Without its node it isn't in the world.
            let Some(node) = child.node else { continue };
            let follows = child.follows();
            let (motions, followed) = match &child.from {
                Origin::Game(worn) => (&worn.motions[..], if follows { stance.motions } else { &[] }),
                Origin::Model(motion) => (std::slice::from_ref(motion), &[][..]),
            };
            let stance = Stance {
                place: attach(&(stance.place * body.nodes()[node])),
                ahead: attach(&(stance.ahead * body.nodes_ahead()[node])),
                moment: stance.moment,
                shade: Shade { opacity: stance.shade.opacity, ..Shade::PLAIN },
                motions,
                followed,
                speech: stance.speech.filter(|_| follows),
                gaze: stance.gaze.filter(|_| follows),
            };
            child.figure.pose(&stance, stock);
        }
    }

    /// Whether it has cloth, or something that hangs on it.
    fn swings(&self) -> bool {
        self.body.as_ref().is_some_and(Body::has_cloth) || self.children.iter().any(|child| child.figure.swings())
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
            body.leave(stock);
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

    /// Calls `visit` with it and everything that hangs on it and is loaded so far that it has a place: those that
    /// [`each_in`](Self::each_in) tells about.
    pub(crate) fn each_placed<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        visit(self);
        if self.body.is_some() {
            let children = self.children.iter().filter(|child| child.node.is_some());
            children.for_each(|child| child.figure.each_placed(visit));
        }
    }

    /// Calls `visit` with it and everything that hangs on it, and where each of them is in a whole step of the game. It is
    /// itself at `place` then.
    pub(crate) fn each_in<'a>(&'a self, step: u64, place: Affine3, visit: &mut impl FnMut(&'a Self, Affine3)) {
        visit(self, place);
        let Some(body) = self.body.as_ref().filter(|_| !self.children.is_empty()) else { return };
        let pose = Pose::new(body.skeleton(), body.plays(), None, Moment { step, fraction: 0.0 });
        for child in &self.children {
            let Some(node) = child.node else { continue };
            child.figure.each_in(step, attach(&(place * pose.place(node))), visit);
        }
    }

    pub(crate) fn id(&self) -> FigureId {
        self.id
    }

    /// Its nodes and clips, once they are loaded.
    pub(crate) fn skeleton(&self) -> Option<&Arc<Skeleton>> {
        self.body.as_ref().map(Body::skeleton)
    }

    /// The clips that move it.
    pub(crate) fn plays(&self) -> &[Play] {
        self.body.as_ref().map_or(&[], Body::plays)
    }

    /// Where it is at the moment of the frame.
    pub(crate) fn place(&self) -> Affine3 {
        self.place
    }

    /// Where a node is at the moment of the frame, once the model is loaded.
    pub(crate) fn node_place(&self, name: &str) -> Option<Affine3> {
        let body = self.body.as_ref()?;
        Some(self.place * body.nodes()[body.skeleton().find_node(name)?])
    }

    /// The same by the place of the node in the model.
    pub(crate) fn node(&self, node: usize) -> Option<Affine3> {
        self.body.as_ref()?.nodes().get(node).map(|node| self.place * *node)
    }

    /// Where a part of the body is at the moment of the frame. What doesn't have it has it at its own place.
    pub(super) fn hook(&self, hook: Hook) -> Affine3 {
        self.own_hook(hook).unwrap_or(self.place)
    }

    /// The same, or nothing when it doesn't have that part.
    pub(super) fn own_hook(&self, hook: Hook) -> Option<Affine3> {
        self.find_hook(hook, self.place, |body, node| body.nodes()[node])
    }

    /// The same in a whole step of the game, in which the figure is at `place`.
    pub(super) fn hook_in(&self, hook: Hook, step: u64, place: Affine3) -> Affine3 {
        let found = self.find_hook(hook, place, |body, node| {
            let mut nodes = vec![Affine3::IDENTITY; body.nodes().len()];
            Pose::new(body.skeleton(), body.plays(), None, Moment { step, fraction: 0.0 }).places(&mut nodes);
            nodes[node]
        });
        found.unwrap_or(place)
    }

    /// `node_of` knows where the nodes of a body are.
    fn find_hook(&self, hook: Hook, place: Affine3, node_of: impl Fn(&Body, usize) -> Affine3) -> Option<Affine3> {
        let body = self.body.as_ref()?;
        let on_body = || Some(place * node_of(body, hook.find(body.skeleton())?));
        let on_head = || {
            self.children.iter().filter(|child| child.follows()).find_map(|child| {
                let (neck, head) = (child.node?, child.figure.body.as_ref()?);
                let node = hook.find(head.skeleton())?;
                Some(attach(&(place * node_of(body, neck))) * node_of(head, node))
            })
        };
        let on_weapon = || {
            let [hand, node] = hook.on_weapon()?;
            let holds =
                |child: &&Child| matches!(&child.from, Origin::Game(worn) if worn.node.eq_ignore_ascii_case(hand));
            self.children.iter().filter(holds).find_map(|child| {
                let (hand, weapon) = (child.node?, child.figure.body.as_ref()?);
                let node = weapon.skeleton().find_node(node)?;
                Some(attach(&(place * node_of(body, hand))) * node_of(weapon, node))
            })
        };
        let found = if hook.is_in_head() { on_head().or_else(on_body) } else { on_body().or_else(on_head) };
        found.or_else(on_weapon).map(|found| attach(&found))
    }

    /// How much larger it is than made.
    pub(crate) fn scale(&self) -> f32 {
        self.place.matrix3.x_axis.length()
    }

    pub(crate) fn opacity(&self) -> f32 {
        self.shade.opacity
    }

    pub(crate) fn class(&self) -> ModelClass {
        self.skeleton().map_or(ModelClass::Other, |skeleton| skeleton.model().class)
    }

    /// The middle of its box.
    pub(crate) fn middle(&self) -> Vec3 {
        let middle = self.loaded().map_or(Vec3::ZERO, |(model, _)| model.asset.bounds.center());
        self.place.transform_point3(middle)
    }

    /// What there is of it on the graphics card, once it is loaded.
    pub(crate) fn body(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    /// The model on the graphics card and its nodes, once they are loaded.
    pub(crate) fn loaded(&self) -> Option<(&Loaded, &Skeleton)> {
        self.body.as_ref().map(|body| (body.model(), &**body.skeleton()))
    }

    /// The meshes that move and can be seen, in the order in which the original draws them: that of the nodes (K1
    /// 0x00473ea0).
    pub(crate) fn moving_pieces<'a>(&'a self, stock: &'a Stock) -> impl Iterator<Item = Piece> + 'a {
        let is_seen = |piece: &Piece| stock.parts.get(piece.part).alpha() > LEAST_ALPHA;
        self.pieces(true).map(|(_, piece)| piece).filter(is_seen)
    }

    /// The meshes of a room that stay as they were made, each with its place in the model.
    pub(crate) fn solid_pieces(&self) -> impl Iterator<Item = (usize, Piece)> + '_ {
        self.pieces(false)
    }

    /// The blades of lightsabers aren't among them, because their trails change their form.
    fn pieces(&self, moving: bool) -> impl Iterator<Item = (usize, Piece)> + '_ {
        self.body.iter().flat_map(move |body| {
            let meshes = body.model().asset.meshes.iter().enumerate();
            let wanted = move |mesh: &ke_assets::Mesh| {
                body.moves(mesh.node) == moving && !matches!(mesh.kind, MeshKind::LightsaberBlade(_))
            };
            meshes.filter(move |(_, mesh)| wanted(mesh)).map(move |(index, _)| (index, body.piece(index)))
        })
    }
}

/// Meshes with no more alpha than this aren't drawn (K1 0x0046ee40).
const LEAST_ALPHA: f32 = 0.001;
