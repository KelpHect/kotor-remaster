//! Sound of both games: decoding, streaming, mixing, placement in space and reverberation.
//!
//! The mixer runs on the sound device's thread, where it takes no lock, allocates nothing and reads no file.

#![forbid(unsafe_code)]
