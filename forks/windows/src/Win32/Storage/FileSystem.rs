// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FILE_FLAGS_AND_ATTRIBUTES(pub u32);
windows_core::flags!(FILE_FLAGS_AND_ATTRIBUTES);
pub const FILE_FLAG_FIRST_PIPE_INSTANCE: FILE_FLAGS_AND_ATTRIBUTES = FILE_FLAGS_AND_ATTRIBUTES(524288);
pub const PIPE_ACCESS_DUPLEX: FILE_FLAGS_AND_ATTRIBUTES = FILE_FLAGS_AND_ATTRIBUTES(3);
pub const SECURITY_IDENTIFICATION: FILE_FLAGS_AND_ATTRIBUTES = FILE_FLAGS_AND_ATTRIBUTES(65536);
