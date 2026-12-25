//! Colors that the original has in its program instead of the layouts.

use ke_math::Vec3;

/// The text of a button that is lit (K1 0x0078d3c0, 0x007a23c0).
pub const LIT: Vec3 = Vec3::new(0.98, 1.0, 0.0);
/// Text that has nothing special about it (K1 0x007a23b4).
pub const PLAIN: Vec3 = Vec3::new(0.0, 0.66, 0.98);
/// The frames of the key mappings (K1 0x007a2390).
pub const FRAME: Vec3 = Vec3::new(0.0, 0.64, 0.96);
/// Something that was changed (K1 0x007a23fc).
pub const CHANGED: Vec3 = Vec3::new(0.95, 0.0, 0.85);
/// Something the character has or gets (K1 0x007a23e4).
pub const OWNED: Vec3 = Vec3::new(0.28, 0.92, 0.11);
/// Something the character can't use or get (K1 0x007a23d8).
pub const REFUSED: Vec3 = Vec3::new(0.74, 0.11, 0.0);
/// Something the player should know at once (K1 0x007a23f0).
pub const WARNING: Vec3 = Vec3::new(0.98, 0.45, 0.0);
/// The text of a control that can't be used now (K1 0x0078d3b4, 0x007a2408).
pub const DISABLED: Vec3 = Vec3::new(0.0, 0.33, 0.49);
