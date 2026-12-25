use std::ops::Range;

use ke_gpu::{MemoryNeed, Rest, Uses};

use crate::Name;

/// What the passes of one frame said about themselves. The lists are used again for the next frame.
#[derive(Debug, Default)]
pub(crate) struct Declared {
    pub(crate) passes: Vec<PassDecl>,
    /// The uses of all passes, pass by pass. A pass has one entry at most for each resource.
    pub(crate) uses: Vec<UseDecl>,
    pub(crate) resources: Vec<ResourceDecl>,
}

/// A pass.
#[derive(Clone, Debug)]
pub(crate) struct PassDecl {
    pub(crate) name: Name,
    /// It would rather run beside the drawing, on the compute queue.
    pub(crate) prefers_compute: bool,
    /// It runs even if no other pass uses what it makes.
    pub(crate) essential: bool,
    /// Its part of [`Declared::uses`].
    pub(crate) uses: Range<usize>,
}

/// What a pass does with one resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UseDecl {
    pub(crate) resource: usize,
    /// One write, or any mix of reads.
    pub(crate) uses: Uses,
    /// Whether what was in the resource before matters. Always so for reads.
    pub(crate) needs_old: bool,
}

/// A buffer or texture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResourceDecl {
    pub(crate) name: Name,
    pub(crate) is_texture: bool,
    pub(crate) origin: Origin,
}

/// Where a resource comes from and what becomes of it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Origin {
    /// It exists for this frame only, in memory that others may use before and after.
    Transient(MemoryNeed),
    /// It lives longer than the frame.
    Lasting {
        /// How earlier work left it.
        rest: Rest,
        /// How the frame has to leave it.
        leave: Leave,
    },
}

/// How the frame leaves a resource that outlives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leave {
    /// In whatever layout the last pass used.
    AsItIs,
    /// Readable by the shaders of both queues, if it was written.
    ForShaders,
    /// Ready for the display.
    ForDisplay,
}

impl Declared {
    pub(crate) fn clear(&mut self) {
        self.passes.clear();
        self.uses.clear();
        self.resources.clear();
    }

    pub(crate) fn uses_of(&self, pass: usize) -> &[UseDecl] {
        &self.uses[self.passes[pass].uses.clone()]
    }
}
