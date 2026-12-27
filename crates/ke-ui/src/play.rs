//! What is on the display while the player walks around, fights and talks.
//!
//! [`Playing`] is there as long as a game runs, and opens everything else.

mod bark;
mod computer;
mod conversation;
mod ending;
mod gains;
mod lesson;
mod map;
mod note;
mod party;
mod pause;
mod playing;
mod rising;
mod slot;
mod target;
mod way_out;

use ke_math::Vec3;

pub(crate) use party::show_leader;
pub use playing::Playing;

use crate::{Extent, Spot, Ui};

/// Actions of the player by their rows in `keymap.2da`, to which the original adds 200 (K1 0x00621210).
mod actions {
    pub const PREVIOUS_TARGET: usize = 4;
    pub const NEXT_TARGET: usize = 5;
    pub const NEXT_LEADER: usize = 6;
    pub const SOLO: usize = 7;
    /// Two keys do the same.
    pub const PAUSE: [usize; 2] = [24, 41];
    pub const SAVE: usize = 18;
    pub const USUAL: usize = 39;
    pub const DISENGAGE: usize = 40;
    pub const FLOURISH: usize = 42;
    pub const TAKE_BACK: usize = 45;
    pub const FREE_LOOK: usize = 8;
    pub const PAUSE_RACE: usize = 53;
    /// The first of nine replies.
    pub const REPLY: usize = 54;
    pub const LOAD: usize = 63;
    pub const HIDE: usize = 64;
}

/// What the screens explain when it comes up for the first time, by the rows of `tutorial.2da`. The callers of K1 0x005edf40
/// know when. The game asks for some others itself.
mod lessons {
    use ke_frame::Lesson;

    pub const FEAT: Lesson = Lesson(0);
    pub const GRENADE: Lesson = Lesson(1);
    pub const MINE: Lesson = Lesson(2);
    pub const FRIENDLY_POWER: Lesson = Lesson(3);
    pub const HOSTILE_POWER: Lesson = Lesson(4);
    pub const ARROWS: Lesson = Lesson(5);
    pub const PAUSE: Lesson = Lesson(6);
    pub const MENU: Lesson = Lesson(7);
    pub const ENTRY: Lesson = Lesson(14);
    pub const TAKE_BACK: Lesson = Lesson(32);
    pub const BASH: Lesson = Lesson(33);
    pub const ATTACK: Lesson = Lesson(34);
    pub const ATTACK_AGAIN: Lesson = Lesson(35);
}

/// What lies over the world but under the controls, over them, and over everything.
const BELOW: i32 = -1;
const ABOVE: i32 = 1;
const OVER_ALL: i32 = 2;

/// Lays a color over the whole display.
fn veil(ui: &mut Ui, color: Vec3, opacity: f32, level: i32) {
    let display = Extent::new(0, 0, ui.display[0], ui.display[1]);
    ui.fill(Spot { color: color.into(), alpha: opacity, level, ..display.into() });
}
