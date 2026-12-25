//! Vectors, rotations and matrices, in 32-bit floats.
//!
//! The space is the games' own: right-handed, Z up, metres. Matrices are stored column by column and multiply column
//! vectors, so `a * b` applies `b` first. Everything is plain arithmetic in a fixed order, so the same input gives the
//! same bits on every machine.

#![forbid(unsafe_code)]

mod affine;
mod angle;
mod mat3;
mod mat4;
mod quat;
pub mod real;
mod vector;

pub use affine::Affine3;
pub use angle::{acos, atan2, sin_cos};
pub use mat3::Mat3;
pub use mat4::Mat4;
pub use quat::Quat;
pub use vector::{Vec2, Vec3, Vec4};
