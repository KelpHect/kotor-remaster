use ke_formats::ResRef;
use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

use crate::{Flight, ObjectId};

/// What the renderer has to know about the world after one step.
///
/// It draws a blend of the last two. Nothing in it points back into the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// The number of the step that made it.
    pub step: u64,
    /// The area.
    pub area: AreaSettings,
    /// The camera the game asks for: in conversations, cutscenes and minigames. The free camera belongs to the renderer.
    pub camera: Option<Camera>,
    /// What changes the whole picture before it is shown.
    pub video: Option<VideoEffect>,
    /// How much of each picture is left in the next one, from 0 to 1, while something makes everything blur with speed.
    pub blur: Option<f32>,
    /// The rooms, in the order of the layout.
    pub rooms: Vec<Room>,
    /// Everything that is drawn besides the rooms.
    pub instances: Vec<Instance>,
    /// Lights that don't belong to a model.
    pub lights: Vec<Light>,
    /// Where the player's side of the world is: the leader of the party. The renderer chooses the lights around it.
    pub focus: Vec3,
    /// Whom the free camera follows when `camera` is empty.
    pub follow: Option<Follow>,
    /// The model of the room from which the player sees the area. The layout of the area says which rooms can be seen from
    /// there. Empty as long as nobody knows.
    pub room: ResRef,
    /// Visual effects on objects and at places: beams, shields, the light of a power.
    pub effects: Vec<VisualEffect>,
    /// What flies: bolts, grenades, lightsabers.
    pub flights: Vec<Flight>,
}

/// How an area looks as a whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaSettings {
    /// The room layout.
    pub layout: ResRef,
    /// The ambient light on objects, red, green and blue from 0 to 1.
    pub ambient: Vec3,
    /// The light of the sun or the moon on objects, from its side.
    pub sun: Vec3,
    /// What the sun or the moon adds to that from all sides.
    pub sun_ambient: Vec3,
    /// The fog, where there is any.
    pub fog: Option<Fog>,
    /// What falls from the sky where the leader is.
    pub weather: Option<Weather>,
    /// What shiny surfaces reflect when their texture asks for the surroundings of the area.
    pub surroundings: ResRef,
}

/// Fog that starts and ends at fixed distances from the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// The color.
    pub color: Vec3,
    /// Where it starts, in metres.
    pub near: f32,
    /// Where nothing else is left to see.
    pub far: f32,
}

/// What falls from the sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// Rain or snow.
    pub kind: Precipitation,
    /// How thick it falls, from 0 to 1.
    pub strength: f32,
    /// A flash of lightning, as long as its light may be seen.
    pub flash: Option<Flash>,
}

/// A flash of lightning.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Flash {
    /// Where its light is.
    pub position: Vec3,
    /// How it flickers: one of three ways, from 1 on.
    pub number: u8,
    /// The step of the game in which it began.
    pub since: u64,
}

/// Something that falls from the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Precipitation {
    /// Rain.
    Rain,
    /// Snow.
    Snow,
}

/// A camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Where it stands.
    pub eye: Vec3,
    /// Where it looks, of length 1.
    pub forward: Vec3,
    /// What is up in the picture, of length 1.
    pub up: Vec3,
    /// The vertical opening angle in degrees.
    pub field_of_view: f32,
    /// How near and how far away something can be to be seen, in metres along the line of sight.
    pub range: [f32; 2],
}

impl Default for Camera {
    /// Looks north from the origin, as far as the cameras of areas see (K1 0x00641010, 0x0063f660).
    fn default() -> Self {
        Self { eye: Vec3::ZERO, forward: Vec3::Y, up: Vec3::Z, field_of_view: 55.0, range: [0.1, 10_000.0] }
    }
}

/// Whom the free camera follows. The row of `camerastyle.2da` that the area names says how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    /// The leader of the party.
    pub object: ObjectId,
    /// How much higher than the node `camerahook` of its model the camera takes it to be, in metres (K1 0x00697580).
    pub height: f32,
}

/// How the whole picture is changed, as when a security camera takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoEffect {
    /// What red, green and blue are multiplied by, and how much of the colours is left then: from 0, all grey, to 1.
    pub colours: Option<(Vec3, f32)>,
    /// Whether bright lines run down the picture.
    pub has_scan_lines: bool,
    /// In K2: somebody has a vision.
    pub is_vision: bool,
    /// In K2: the same all over the picture.
    pub is_full_vision: bool,
    /// In K2: somebody sees by the Force.
    pub is_force_sight: bool,
    /// In K2: how far somebody's fury has gone, up to 3. Nothing for 0.
    pub fury: u8,
}

/// What a room does besides standing there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    /// The model, by which the layout knows the room.
    pub model: ResRef,
    /// The clips that move it, all on top of each other. A room doesn't have to have them.
    pub motions: Vec<Motion>,
}

/// Where something stands and how it is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Place {
    /// Where.
    pub position: Vec3,
    /// The turn that takes the model's own space to that of the area.
    pub turn: Quat,
}

/// A model in the world. What nobody can see isn't in the picture.
///
/// End it with `..Instance::default()`, because it may get more fields: a solid model as it was made, that stands still.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// The object it belongs to. The same object keeps its id from step to step, so the renderer knows what moved.
    pub object: ObjectId,
    /// The model.
    pub model: ResRef,
    /// The texture that takes the place of the model's own, such as skin or clothes.
    pub texture: Option<ResRef>,
    /// Where it stands.
    pub place: Place,
    /// How much larger it is than made.
    pub scale: f32,
    /// From 0, where it can't be seen, to 1, where it is solid.
    pub opacity: f32,
    /// By how much its own colour is multiplied.
    pub tint: Vec3,
    /// The light it gives off by itself, besides that of its material.
    pub glow: Vec3,
    /// What all of its surface reflects, whatever its texture says.
    pub environment: Option<ResRef>,
    /// The clips that move it, in this order: first those that move the whole body, then those that play on top, each from
    /// old to new. One that has ended is here for as long as something of it can still be seen. Without any the model is in
    /// its resting pose.
    pub motions: Vec<Motion>,
    /// A model whose clips are searched before its own. Cutscenes bring the clips of their actors this way.
    pub clips_of: Option<ResRef>,
    /// The line it speaks.
    pub speech: Option<Speech>,
    /// Whom its head follows.
    pub look: Option<Look>,
    /// How near the free camera comes to its middle, in metres. 0 for what it goes through (K1 0x004bf650).
    pub camera_space: f32,
    /// What hangs on it: weapons in hands, masks, a head.
    pub attachments: Vec<Attachment>,
}

/// A line that somebody speaks. The mouth moves with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speech {
    /// The file with the shapes of the mouth.
    pub lip: ResRef,
    /// The step in which the voice starts.
    pub since: u64,
}

/// Somebody that a head follows, on top of all clips. The head turns at the node `hturn_g`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The one it follows. The head looks at the node `camerahook` of that one's model, or at its place when it has none.
    pub at: ObjectId,
    /// How far the head turns to each side, in radians.
    pub sideways: f32,
    /// How far it turns up and down, in radians.
    pub upwards: f32,
}

/// A clip that plays on a model. From this alone everybody can work out which moment of the clip shows at any time.
///
/// The same clip, layer and first step mean the same motion in another snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// The name of the clip in the model or the models it builds on.
    pub clip: ResRef,
    /// The step in which it started. The next one is the first in which it moves the model.
    pub since: u64,
    /// The moment of the clip in that step, in seconds. It lies outside of the clip when the speed has changed since then.
    pub from: f32,
    /// How fast it plays: 1 is as made, below 0 is backwards.
    pub speed: f32,
    /// Whether it starts again at its end.
    pub looping: bool,
    /// Whether it plays on top of the others, or else in their place.
    pub overlay: bool,
    /// How many seconds it takes to win the model over from what moved it before. 0 is at once.
    pub blend: f32,
    /// How far it had come with that when it started, from 0 to 1.
    pub weight: f32,
    /// From the step after this one it lets go of the model bit by bit.
    pub fade: Option<u64>,
    /// The last step in which it moves the model.
    pub cut: Option<u64>,
}

/// A model that hangs on a node of another.
///
/// End it with `..Attachment::default()`, because it may get more fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attachment {
    /// The model.
    pub model: ResRef,
    /// The name of the node it hangs on.
    pub node: &'static str,
    /// The texture that takes the place of the model's own.
    pub texture: Option<ResRef>,
    /// What all of its surface reflects, whatever its texture says.
    pub environment: Option<ResRef>,
    /// Whether it also plays the clips of the body it hangs on, as heads do.
    pub follows: bool,
    /// The clips of its own, in the order of [`Instance::motions`].
    pub motions: Vec<Motion>,
    /// What hangs on it in turn, such as a mask on a head.
    pub attachments: Vec<Attachment>,
}

impl Default for Instance {
    fn default() -> Self {
        Self {
            object: ObjectId::INVALID,
            model: ResRef::default(),
            texture: None,
            place: Place::default(),
            scale: 1.0,
            opacity: 1.0,
            tint: Vec3::ONE,
            glow: Vec3::ZERO,
            environment: None,
            motions: Vec::new(),
            clips_of: None,
            speech: None,
            look: None,
            camera_space: 0.0,
            attachments: Vec::new(),
        }
    }
}

/// A light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Where it stands.
    pub position: Vec3,
    /// The color, multiplied by the strength.
    pub color: Vec3,
    /// How far it reaches, in metres.
    pub radius: f32,
}

/// A visual effect. What it looks like in detail, its models, clips, lights and sounds, is the renderer's business.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct VisualEffect {
    /// Its number. No other one ever has the same.
    pub id: u32,
    /// What it looks like.
    pub look: EffectLook,
    /// Where it runs.
    pub on: EffectTarget,
    /// Whom it comes from. A beam starts there.
    pub source: Option<ObjectId>,
    /// At which part of the body a beam starts: `BODY_NODE_*` of scripts.
    pub source_node: u8,
    /// The step in which it started.
    pub since: u64,
    /// Whether it goes on until it is no longer listed. One that doesn't plays once and stays listed for a second, so that
    /// nobody misses it who doesn't look at every step.
    pub lasts: bool,
}

/// What a visual effect looks like.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum EffectLook {
    /// The row of `visualeffects.2da` with this label.
    Row(u16),
    /// An effect model by its name.
    Model(ResRef),
    /// The model at the hand of somebody who casts a power. It goes along with the node `handconjure` of his body and plays
    /// its clip `cast01` once (K1 0x00696250).
    Hand(ResRef),
}

/// Where a visual effect runs.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub enum EffectTarget {
    /// On an object, wherever it goes.
    Object(ObjectId),
    /// At the place where a node of an object is when the effect begins. Where its model has no such node, that is a metre
    /// above its feet.
    Node(ObjectId, ResRef),
    /// At a place.
    Place(Place),
}
