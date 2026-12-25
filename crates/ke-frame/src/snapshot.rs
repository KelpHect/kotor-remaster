use ke_formats::ResRef;
use ke_math::Vec3;

use crate::ObjectId;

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
    /// Everything that is drawn besides the rooms.
    pub instances: Vec<Instance>,
    /// Lights that don't belong to a model.
    pub lights: Vec<Light>,
    /// Effects that don't belong to an object.
    pub emitters: Vec<Emitter>,
}

/// How an area looks as a whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaSettings {
    /// The room layout.
    pub layout: ResRef,
    /// The ambient light on objects, red, green and blue from 0 to 1.
    pub ambient: Vec3,
    /// The direct light on objects.
    pub sun: Vec3,
    /// The fog, where there is any.
    pub fog: Option<Fog>,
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
}

/// Where something stands and which way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Where.
    pub position: Vec3,
    /// The turn about the vertical axis in radians, against the clock from +X.
    pub bearing: f32,
}

/// A model in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// The object it belongs to. The same object keeps its id from step to step, so the renderer knows what moved.
    pub object: ObjectId,
    /// The model.
    pub model: ResRef,
    /// Where it stands.
    pub place: Place,
    /// Whether it is drawn at all.
    pub visible: bool,
    /// What it plays. Nothing means the model's resting pose.
    pub motion: Option<Motion>,
    /// Models that hang on it: weapons in hands, masks, heads.
    pub attachments: Vec<Attachment>,
}

/// A clip that plays on a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// The name of the clip in the model or the models it builds on.
    pub clip: String,
    /// The step in which it started.
    pub since: u64,
    /// How fast it plays; 1 is as made.
    pub speed: f32,
    /// Whether it starts again at its end.
    pub looping: bool,
}

/// A model that hangs on a node of another.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// The model.
    pub model: ResRef,
    /// The name of the node it hangs on.
    pub node: String,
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

/// An effect model that plays at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    /// The model.
    pub model: ResRef,
    /// Where it stands.
    pub place: Place,
    /// The step in which it started.
    pub since: u64,
}
