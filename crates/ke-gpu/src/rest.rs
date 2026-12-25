use crate::{Layout, SyncPoint};

/// How the work submitted so far leaves a resource that lives longer than a frame.
///
/// The render graph reads and writes it. Code that uses a resource outside of the graph, such as an upload, says so with
/// `set_rest`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rest {
    /// The layout of a texture. Always [`Layout::Undefined`] for buffers.
    pub layout: Layout,
    /// Whether anything was written into it yet.
    pub filled: bool,
    /// The last submission of each queue that wrote it, by [`QueueKind`](crate::QueueKind).
    pub written: [Option<SyncPoint>; 3],
    /// The last submission of each queue that read it.
    pub read: [Option<SyncPoint>; 3],
}
