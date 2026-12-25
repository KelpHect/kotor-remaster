//! Colors that the original has in its program instead of the layouts.

use ke_math::Vec3;

/// The text of a button that is lit (K1 0x0078d3c0, 0x007a23c0).
pub const LIT: Vec3 = Vec3::new(0.98, 1.0, 0.0);
/// Text that has nothing special about it (K1 0x007a23b4).
pub const PLAIN: Vec3 = Vec3::new(0.0, 0.66, 0.98);
/// The text of a control that can't be used now (K1 0x0078d3b4, 0x007a2408).
pub const DISABLED: Vec3 = Vec3::new(0.0, 0.33, 0.49);
