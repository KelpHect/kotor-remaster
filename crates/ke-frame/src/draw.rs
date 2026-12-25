use ke_formats::ResRef;
use ke_math::Vec2;

use crate::Attachment;

/// What the interface wants drawn over the picture, in this order.
///
/// Places are pixels of the display, counted from its top left corner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawList {
    /// The parts, the lowest first.
    pub items: Vec<DrawItem>,
}

/// One part of a [`DrawList`].
#[derive(Clone, Debug, PartialEq)]
pub enum DrawItem {
    /// A picture, a letter or an area of one color.
    Quad(Quad),
    /// A 3D picture.
    Stage(Box<StageView>),
}

/// Four corners with a picture or a color between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    /// The corners on the display: top left, bottom left, bottom right, top right of an upright quad.
    pub corners: [Vec2; 4],
    /// The places in the picture that lie at the corners. (0, 0) is the picture's top left corner and (1, 1) its bottom
    /// right one. The picture doesn't repeat.
    pub uv: [Vec2; 4],
    /// The picture. Without one the quad has a single color.
    pub image: Option<ImageId>,
    /// How the picture is read between its pixels.
    pub filter: Filter,
    /// Red, green, blue and alpha, multiplied with those of the picture.
    pub color: [u8; 4],
    /// How it is mixed with what is there.
    pub blend: Blend,
    /// Nothing is drawn outside of this.
    pub clip: Rect,
}

/// How a picture is read between its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    /// Straight lines from pixel to pixel.
    #[default]
    Linear,
    /// The nearest pixel counts.
    Nearest,
    /// For letters that are drawn larger than they are: a curve through the pixels (Catmull-Rom), in which colors count
    /// by their alpha. The alpha then gets edges as sharp as the display can show: with `n` pixels of the display for one
    /// of the picture it is `clamp((alpha - 0.5) * n + 0.5, 0, 1)`. Only the part of the picture that the quad shows is
    /// read, since the next letter begins beside it.
    Sharp,
}

/// The number of a picture, given out by whoever loads pictures for the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageId(pub u32);

/// How a color is mixed with what is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Covers it by its alpha.
    #[default]
    Alpha,
    /// Is added to it, multiplied with its alpha.
    Add,
}

/// A rectangle on the display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The top left corner.
    pub min: Vec2,
    /// The bottom right corner.
    pub max: Vec2,
}

/// A 3D picture in the interface: a stage seen by a camera of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct StageView {
    /// Where the picture goes. Its shape is the camera's.
    pub place: Rect,
    /// Nothing is drawn outside of this.
    pub clip: Rect,
    /// What is on the stage.
    pub stage: Stage,
}

/// Models on an empty stage. Only the lights that belong to the models light it: there is no sun and nothing around it (K1
/// 0x004587a0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// The models.
    pub models: Vec<StageModel>,
    /// The camera.
    pub camera: StageCamera,
}

/// A model on a stage.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageModel {
    /// The name of the model.
    pub model: String,
    /// The texture that takes the place of the model's own.
    pub texture: Option<ResRef>,
    /// Models that hang on it: the head of a character, a mask.
    pub attachments: Vec<Attachment>,
    /// How far it is turned about the vertical axis from how it was made, in degrees against the clock. Characters are made
    /// looking along +Y; the original lets them look along +X on its stages, which is -90.
    pub turn: f32,
    /// The node of another model that it hangs on. Without one it stands in the middle of the stage.
    pub stands_on: Option<StageHook>,
    /// The clips it plays and for how many seconds each has been playing. A later one wins over an earlier one.
    pub clips: Vec<StageClip>,
}

/// The place on a stage where a model hangs on another one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StageHook {
    /// The position of the other model in [`Stage::models`]. It comes before the one that hangs on it.
    pub model: usize,
    /// The name of the node. A model whose node is missing stands in the middle of the stage.
    pub node: String,
}

/// A clip that plays on a stage. A model without a clip of this name plays nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageClip {
    /// The name of the clip in the model.
    pub name: String,
    /// For how long it has been playing.
    pub seconds: f32,
    /// Whether it starts again at its end.
    pub looping: bool,
    /// Whether it begins only when the clip before it in the list has ended. Whoever shows it doesn't know when that is, so
    /// `seconds` counts from the beginning of the clip before.
    pub follows: bool,
}

/// A camera that is fixed to a node of a model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageCamera {
    /// The position of the model in [`Stage::models`].
    pub model: usize,
    /// The name of the node.
    pub node: String,
    /// The vertical opening angle in degrees.
    pub field_of_view: f32,
    /// What lifts it above the node.
    pub raise: Option<StageRaise>,
}

/// Lifts a camera by the height of a character, so that it looks at the face of tall and small ones alike.
///
/// That height is the one of the node `camerahook` in the resting pose of the character's model, or of `head_g` in a model
/// without it (K1 0x006974d0, 0x006973b0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageRaise {
    /// The position of the character in [`Stage::models`].
    pub by: usize,
    /// Which way is up.
    pub along: RaiseAxis,
}

/// Which way a camera is lifted (K1 0x0049f4f0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaiseAxis {
    /// Up on the stage.
    Stage,
    /// Up in the picture.
    Picture,
}

impl Rect {
    /// The rectangle between two corners.
    pub const fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    /// Whether nothing lies in it.
    pub fn is_empty(&self) -> bool {
        self.min.x >= self.max.x || self.min.y >= self.max.y
    }

    /// The part that both cover.
    pub fn intersection(&self, other: &Self) -> Self {
        Self { min: self.min.max(other.min), max: self.max.min(other.max) }
    }
}
