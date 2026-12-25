//! The part of Microsoft's Windows bindings that our crates use, under the paths of the crate `windows`.
//!
//! [`core`] is written by hand. `Win32` is written by `tools/windows/bindings.py`: name something new in a crate and run
//! it again. `NOTES.md` has the rest.

pub mod core;

#[rustfmt::skip]
#[allow(
    clippy::all,
    clippy::undocumented_unsafe_blocks,
    missing_docs,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unused_imports,
    unused_qualifications,
    reason = "written by a tool, with the names of Microsoft's headers"
)]
pub mod Win32;
