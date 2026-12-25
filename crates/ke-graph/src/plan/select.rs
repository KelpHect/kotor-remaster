use ke_gpu::Layout;

use crate::GraphError;
use crate::declare::{Declared, Origin};

/// Finds passes that need what nobody wrote, and passes whose work the next one wipes out.
pub(super) fn check(frame: &Declared) -> Result<(), GraphError> {
    #[derive(Clone, Copy, Default)]
    struct Content {
        filled: bool,
        writer: Option<usize>,
        used: bool,
    }
    let mut contents: Vec<Content> = Vec::with_capacity(frame.resources.len());
    contents.extend(frame.resources.iter().map(|resource| {
        // A texture without a layout has lost its contents, whatever else is said about it.
        let filled = matches!(resource.origin, Origin::Lasting { rest, .. }
            if rest.filled && (rest.layout != Layout::Undefined || !resource.is_texture));
        Content { filled, ..Default::default() }
    }));
    for (index, pass) in frame.passes.iter().enumerate() {
        for used in frame.uses_of(index) {
            let content = &mut contents[used.resource];
            let resource = frame.resources[used.resource].name;
            if used.needs_old && !content.filled {
                return Err(GraphError::Unwritten { pass: pass.name, resource });
            }
            if used.uses.writes() {
                if let (false, false, Some(first)) = (used.needs_old, content.used, content.writer) {
                    let first = frame.passes[first].name;
                    return Err(GraphError::Overwritten { first, second: pass.name, resource });
                }
                *content = Content { filled: true, writer: Some(index), used: false };
            } else {
                content.used = true;
            }
        }
    }
    Ok(())
}

/// Keeps the passes that make something which a kept pass, or somebody after the frame, uses.
pub(super) fn cull(frame: &Declared, kept: &mut Vec<bool>, wanted: &mut Vec<bool>) {
    kept.clear();
    kept.resize(frame.passes.len(), false);
    // Whether the content that a resource has at this point of the frame, going backwards, matters to anybody.
    wanted.clear();
    wanted.extend(frame.resources.iter().map(|resource| matches!(resource.origin, Origin::Lasting { .. })));
    for (index, pass) in frame.passes.iter().enumerate().rev() {
        let uses = frame.uses_of(index);
        if pass.essential || uses.iter().any(|used| used.uses.writes() && wanted[used.resource]) {
            kept[index] = true;
            for used in uses {
                wanted[used.resource] = used.needs_old;
            }
        }
    }
}
