use std::fmt;

use ke_formats::ResRef;
use ke_reflect::{DecodeError, Decoder, Encoder, Kind, Reflect, Type};

/// A mesh of a room, or of an object that stands in the area. Files write it as `m26ac_se2/Box01c01`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MeshName {
    /// The model.
    pub model: ResRef,
    /// The node of the model.
    pub node: String,
}

impl MeshName {
    /// From the names of a model and a node.
    pub fn new(model: ResRef, node: &str) -> Self {
        Self { model, node: node.to_owned() }
    }

    /// Whether it names this node of this model, without regard to case.
    pub fn is(&self, model: ResRef, node: &str) -> bool {
        self.model == model && self.node.eq_ignore_ascii_case(node)
    }
}

impl Reflect for MeshName {
    fn describe() -> &'static Type {
        const {
            &Type {
                name: "MeshName",
                docs: "A mesh of a room, or of an object that stands in the area: `model/node`.",
                ..Type::unnamed(Kind::Text)
            }
        }
    }

    fn encode(&self, out: &mut Encoder) {
        out.text(&self.to_string());
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let start = input.offset();
        let name = input.text()?.split_once('/');
        let name = name.and_then(|(model, node)| Some(Self::new(ResRef::new(model)?, node)));
        name.ok_or_else(|| input.error(start, "a mesh is written as `model/node`"))
    }
}

impl fmt::Display for MeshName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.model, self.node)
    }
}
