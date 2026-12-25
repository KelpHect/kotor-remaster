//! What is on the display while the player walks around, fights and talks.
//!
//! [`Playing`] is there as long as a game runs, and opens everything else.

mod gains;
mod lesson;
mod map;
mod party;
mod pause;
mod playing;
mod rising;
mod slot;
mod target;

pub use playing::Playing;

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
    pub const TAKE_BACK: usize = 45;
    pub const LOAD: usize = 63;
    pub const HIDE: usize = 64;
}

/// What the screens explain when it comes up for the first time, by the rows of `tutorial.2da`. The callers of K1 0x005edf40
/// know when.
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
    pub const ENEMY: Lesson = Lesson(21);
    pub const TAKE_BACK: Lesson = Lesson(32);
    pub const BASH: Lesson = Lesson(33);
    pub const ATTACK: Lesson = Lesson(34);
    pub const ATTACK_AGAIN: Lesson = Lesson(35);
}

/// What lies over the world but under the controls, and over them.
const BELOW: i32 = -1;
const ABOVE: i32 = 1;
