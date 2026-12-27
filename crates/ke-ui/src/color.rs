//! Colors that the originals have in their programs instead of the layouts.
//!
//! K1 has them in a table (0x007a2390 to 0x007a2408). K2 makes them one by one when it starts (0x00984530 to 0x00984a60):
//! K1's are still there, but its interface is green.

use ke_math::Vec3;

use crate::Both;

/// A color in both games.
pub type Color = Both<Vec3>;

const fn both(k1: [f32; 3], k2: [f32; 3]) -> Color {
    Both(Vec3::from_array(k1), Vec3::from_array(k2))
}

/// The colors of a picture as they are.
pub const WHITE: Color = both([1.0; 3], [1.0; 3]);
/// The surroundings of letters that have to be read on a map.
pub(crate) const BLACK: Color = both([0.0; 3], [0.0; 3]);
/// The text of a button that is lit (K1 0x0078d3c0, 0x007a23c0; K2 0x00a7fdac).
pub const LIT: Color = both([0.98, 1.0, 0.0], [0.7, 0.7, 0.6]);
/// Text that has nothing special about it (K1 0x007a23b4, K2 0x00a7fe24).
pub const PLAIN: Color = both([0.0, 0.66, 0.98], [0.1, 0.7, 0.55]);
/// The frames of the key mappings (K1 0x007a2390, K2 0x00a7fde8).
pub const FRAME: Color = both([0.0, 0.64, 0.96], [0.05, 0.35, 0.27]);
/// The frames of the shops and of Pazaak in K2 (0x00a7fddc), and those of its workbenches and of the galaxy map (0x00a7fe3c).
pub(crate) const GOLD_FRAME: Color = both([0.0, 0.64, 0.96], [0.31, 0.25, 0.09]);
pub(crate) const BLUE_FRAME: Color = both([0.0, 0.64, 0.96], [0.0, 0.33, 0.5]);
/// The text of a page with such frames (K2 0x00a7fd64).
pub(crate) const BLUE: Color = both([0.0, 0.66, 0.98], [0.0, 0.66, 0.98]);
/// Something that was changed or is new (K1 0x007a23fc, K2 0x00a7fe48).
pub const CHANGED: Color = both([0.95, 0.0, 0.85], [0.95, 0.66, 0.3]);
/// Something the character has or gets, and a number that something makes better (K1 0x007a23e4, K2 0x00a7fe48).
pub const OWNED: Color = both([0.28, 0.92, 0.11], [0.95, 0.66, 0.3]);
/// Something the character can't use or get (K1 0x007a23d8, K2 0x00a7fdd0).
pub const REFUSED: Color = both([0.74, 0.11, 0.0], [0.74, 0.11, 0.0]);
/// Hit points that come back, over somebody's head (K1 0x007a23e4, K2 0x00a7fdb8).
pub const HEALING: Color = both([0.28, 0.92, 0.11], [0.28, 0.92, 0.11]);
/// Experience points, over the leader's head (K1 0x007a23fc, K2 0x00a7fd40).
pub const EXPERIENCE: Color = both([0.95, 0.0, 0.85], [0.95, 0.0, 0.85]);
/// Something the player should know at once (K1 0x007a23f0, K2 0x00a7fe30).
pub const WARNING: Color = both([0.98, 0.45, 0.0], [0.98, 0.45, 0.0]);
/// The text of something that can't be used now (K1 0x007a2408, K2 0x00a7fd4c).
pub const DISABLED: Color = both([0.0, 0.33, 0.49], [0.4, 0.4, 0.3]);
/// The frame of a button that does nothing now (K1 0x007a2384, K2 0x00a7fd4c).
pub(crate) const DIM_FRAME: Color = both([0.35; 3], [0.4, 0.4, 0.3]);
/// The frame of something that can't be learned now (K1 0x007a2384, K2 0x00a7fd70).
pub(crate) const GRAY_FRAME: Color = both([0.35; 3], [0.35; 3]);
/// The text of a button that is switched off (K1 0x0078d3b4). K2 has a color of its own for that, [`SWITCHED_OFF`], but most of
/// its screens take another (such as 0x00854a00), and give the frame that of [`DISABLED`].
pub(crate) const OFF: Color = both([0.0, 0.33, 0.49], [0.05, 0.35, 0.27]);
/// The text of a control that is switched off, where the screen doesn't choose a color itself (K1 0x0078d3b4, K2 0x00a1ba20).
pub(crate) const SWITCHED_OFF: Color = both([0.0, 0.33, 0.49], [0.13, 0.9, 0.7]);
