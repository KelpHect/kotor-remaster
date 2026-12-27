use ke_formats::{Game, TwoDa};
use ke_frame::{MinigameButton, Settings};
use ke_math::Vec2;
use ke_platform::{Pad, PadKey};
use ke_ui::KeyMap;

use super::controls::Controls;

/// The keys for walking and looking around, and those for races and turrets, with the changes of the player.
#[derive(Debug, Default)]
pub struct Keys {
    walking: [Option<u8>; ACTIONS.len()],
    riding: [Option<u8>; RIDING.len()],
}

/// The actions by their names in `keymap.2da`, where the two games have them in different rows.
const ACTIONS: [&str; 9] = [
    "ActionUp",
    "ActionDown",
    "ActionLeft",
    "ActionRight",
    "CameraRotateLeft",
    "CameraRotateRight",
    "LeftLookabout",
    "RightLookabout",
    "WALKMODIFY",
];

/// Those for races and turrets: two keys for each direction, one that shoots, and one that gives a race up.
const RIDING: [&str; 10] = [
    "MGActionUp",
    "ArrowUp",
    "MGActionDown",
    "ArrowDown",
    "MGActionLeft",
    "ArrowLeft",
    "MGActionRight",
    "ArrowRight",
    "MGshoot",
    "CancleCombat",
];

/// What the player does in a race or at a turret.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Riding {
    /// To the right and up, each from -1 to 1.
    pub steering: Vec2,
    /// How far the mouse has gone to the right and up, in its own counts.
    pub mouse: Vec2,
    pub buttons: Vec<MinigameButton>,
}

/// What the player does with the leader and the camera at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steering {
    /// Where the leader goes, seen from the camera: x to the right, y ahead, at most 1 long.
    pub movement: Vec2,
    /// How the camera turns, from -1, which is to the right, to 1.
    pub turn: f32,
    /// How far the mouse turns the camera to the left, in degrees.
    pub mouse: f32,
    /// How the camera tilts, from -1, which is down, to 1, and how far the mouse tilts it up, in degrees. Only in K2.
    pub tilt: f32,
    pub mouse_tilt: f32,
    /// The mouse turns the camera and moves no pointer.
    pub is_looking: bool,
}

/// The share of its way that somebody goes who walks instead of running. The original walks up to a share of 0.6 (K1
/// 0x007a22f4).
const WALK: f32 = 0.5;

impl Keys {
    pub fn new(table: &TwoDa, settings: &Settings) -> Self {
        let (map, names) = (KeyMap::new(table, &settings.keys), table.column("name"));
        let is_called =
            |row: &usize, action: &str| table.text(*row, names).is_some_and(|name| name.eq_ignore_ascii_case(action));
        let key = |action: &str| map.key((0..table.rows()).find(|row| is_called(row, action))?);
        Self { walking: ACTIONS.map(key), riding: RIDING.map(key) }
    }
}

impl Riding {
    /// What the keys, the mouse and the controller say (K1 0x006227e0, K2 0x007ac470).
    pub fn read(controls: &Controls, keys: &Keys, settings: &Settings, game: Game) -> Self {
        let is_down = |key: Option<u8>| key.is_some_and(|key| controls.is_down(key));
        let [up, up_too, back, back_too, left, left_too, right, right_too, shoot, give_up] = keys.riding;
        let axis = |more: [Option<u8>; 2], less: [Option<u8>; 2]| {
            let [more, less] = [more, less].map(|keys| i8::from(keys.into_iter().any(is_down)));
            f32::from(more - less)
        };
        let keys = Vec2::new(axis([right, right_too], [left, left_too]), axis([up, up_too], [back, back_too]));
        let steering = (keys + Vec2::from_array(controls.pad().left_stick)).clamp(-Vec2::ONE, Vec2::ONE);
        let [x, y] = controls.mouse().map(|counts| counts as f32);
        let upright = Vec2::new(1.0, if settings.gameplay.reverse_minigames { -1.0 } else { 1.0 });
        // Every press counts once, at turrets too. In K2 the key and the other button of the mouse are for jumps.
        let went_down = |key: Option<u8>| key.is_some_and(|key| controls.went_down(key));
        let ([main, other], key) = (controls.is_clicked(), went_down(shoot));
        let (key_fires, jumps, gives_up) = match game {
            Game::K1 => (key, false, false),
            Game::K2 => (false, key || other, went_down(give_up)),
        };
        let pressed = [
            (main || key_fires || controls.pad_went_down(PadKey::A), MinigameButton::Fire),
            (jumps || controls.pad_went_down(PadKey::X), MinigameButton::Jump),
            (gives_up || game == Game::K2 && controls.pad_went_down(PadKey::Y), MinigameButton::GiveUp),
        ];
        Self {
            steering: steering * upright,
            mouse: Vec2::new(x, -y) * upright,
            buttons: pressed.into_iter().filter(|(is_down, _)| *is_down).map(|(_, button)| button).collect(),
        }
    }
}

impl Steering {
    /// What the keys, the mouse and the controller say on a display of this width.
    pub fn read(controls: &Controls, keys: &Keys, settings: &Settings, width: u32, game: Game) -> Self {
        let [ahead, back, left, right, turn_left, turn_right, look, look_too, walk] =
            keys.walking.map(|key| key.is_some_and(|key| controls.is_down(key)));
        let axis = |more: bool, less: bool| f32::from(i8::from(more) - i8::from(less));
        let Pad { left_stick, right_stick, .. } = controls.pad();
        let movement = Vec2::new(axis(right, left), axis(ahead, back)) * if walk { WALK } else { 1.0 };
        let movement = movement + Vec2::from_array(left_stick);
        let movement = movement / movement.length().max(1.0);
        // K1 0x006391a0. The setting makes looking around the usual, and the keys for it do the opposite then.
        let is_looking = (look || look_too) != settings.gameplay.mouse_look;
        let turn = axis(turn_left, turn_right) - right_stick[0];
        // K2 0x0078c350. The option turns the mouse and the stick round, each from its own side.
        let upright = if settings.gameplay.reverse_view { 1.0 } else { -1.0 };
        let tilt = if game == Game::K2 { -upright * right_stick[1] } else { 0.0 };
        if !is_looking {
            let turn = if turn == 0.0 { at_edge(controls.pointer(), width) } else { turn };
            return Self { movement, turn: turn.clamp(-1.0, 1.0), tilt, ..Self::default() };
        }
        let degrees = degrees_per_count(settings);
        let [mouse, down] = controls.mouse().map(|counts| counts as f32 * degrees);
        let mouse_tilt = if game == Game::K2 { -down * upright * TILT } else { 0.0 };
        // The main button makes the leader go where the player looks (K1 0x006227e0).
        let goes = controls.is_pressed() && movement.y >= 0.0;
        let movement = if goes { Vec2::new(movement.x, 1.0).normalize() } else { movement };
        Self { movement, turn: turn.clamp(-1.0, 1.0), mouse: -mouse, tilt, mouse_tilt, is_looking }
    }
}

impl Steering {
    /// The same while the player looks around with the leader's own eyes. The leader goes nowhere, the keys for that tilt the
    /// view or turn it, and so does the mouse, for which there is no pointer (K1 0x006227e0, 0x005f5e10).
    pub fn with_own_eyes(controls: &Controls, keys: &Keys, settings: &Settings, game: Game) -> Self {
        let [ahead, back, left, right, turn_left, turn_right, ..] =
            keys.walking.map(|key| key.is_some_and(|key| controls.is_down(key)));
        let axis = |more: bool, less: bool| f32::from(i8::from(more) - i8::from(less));
        let degrees = degrees_per_count(settings);
        let [across, down] = controls.mouse().map(|counts| counts as f32 * degrees);
        // The option of K2 turns this round too.
        let upright = if settings.gameplay.reverse_view && game == Game::K2 { -1.0 } else { 1.0 };
        let Pad { left_stick, right_stick, .. } = controls.pad();
        let turn = axis(turn_left || left, turn_right || right) - left_stick[0] - right_stick[0];
        Self {
            movement: Vec2::ZERO,
            turn: turn.clamp(-1.0, 1.0),
            mouse: -across,
            tilt: (axis(ahead, back) + left_stick[1] + right_stick[1] * upright).clamp(-1.0, 1.0),
            mouse_tilt: -down * upright,
            is_looking: true,
        }
    }
}

/// How many degrees one count of the mouse is.
fn degrees_per_count(settings: &Settings) -> f32 {
    (10.0 + 0.45 * f32::from(settings.mouse.sensitivity)) / COUNTS
}

/// How far the mouse tilts the camera when the same way would turn it by a degree. In the original it depends on how many
/// pictures there are: this is for 60 in a second (K2 0x007e08a0).
const TILT: f32 = 1.0 / 6.0;

/// How many counts of the mouse are the unit of the original (K1 0x007a2278). The setting says how many degrees that is (K1
/// 0x0061d5b0).
const COUNTS: f32 = 100.0;

/// A pointer at the left or the right edge of the display turns the camera (K1 0x005f5e10).
fn at_edge(pointer: Option<Vec2>, width: u32) -> f32 {
    let edge = (width as f32 * EDGE).floor().max(2.0);
    match pointer {
        Some(pointer) if pointer.x <= edge => 1.0,
        Some(pointer) if pointer.x >= width as f32 - edge => -1.0,
        _ => 0.0,
    }
}

/// The share of the display that is its edge (K1 0x007a2444).
const EDGE: f32 = 0.001;

#[cfg(test)]
mod tests {
    use ke_platform::{Event, Key, MouseButton};

    use super::*;

    const TABLE: &str = "2DA V2.0\n\nname language0\n0 ActionUp 73\n1 ActionLeft 76\n2 CameraRotateLeft 51\n3 LeftLookabout 28\n\
                         4 WALKMODIFY 52\n5 MGActionUp 73\n6 MGActionLeft 51\n7 ArrowLeft 76\n8 MGshoot 28\n\
                         9 CancleCombat 52\n";
    const W: Key = Key(0x11);
    const A: Key = Key(0x1E);
    const B: Key = Key(0x30);
    const CONTROL: Key = Key(0x1D);

    fn steer(events: &[Event], settings: &Settings) -> Steering {
        let keys = Keys::new(&TwoDa::read(TABLE.as_bytes()).expect("a table"), settings);
        let mut controls = Controls::default();
        controls.take_in(events, None, settings, 0.0);
        Steering::read(&controls, &keys, settings, 1000, Game::K1)
    }

    #[test]
    fn keys_steer_the_leader_and_the_camera() {
        let settings = Settings::default();
        let ahead = Steering { movement: Vec2::Y, ..Steering::default() };
        assert_eq!(steer(&[Event::KeyDown(W)], &settings), ahead);
        assert_eq!(steer(&[Event::KeyDown(W), Event::KeyDown(A)], &settings), Steering { turn: 1.0, ..ahead });
        let walking = Steering { movement: Vec2::Y * WALK, ..ahead };
        assert_eq!(steer(&[Event::KeyDown(W), Event::KeyDown(B)], &settings), walking);
        assert_eq!(steer(&[Event::KeyDown(W), Event::KeyUp(W)], &settings), Steering::default());
    }

    #[test]
    fn only_k2_tilts_the_view_and_an_option_turns_that_round() {
        let keys = Keys::new(&TwoDa::read(TABLE.as_bytes()).expect("a table"), &Settings::default());
        let mut controls = Controls::default();
        let mut settings = Settings::default();
        settings.gameplay.mouse_look = true;
        settings.mouse.sensitivity = 0;
        let mut stick = Pad::default();
        stick.right_stick = [0.0, 1.0];
        controls.take_in(&[Event::MouseMoved([0, 60])], Some(stick), &settings, 0.0);
        let mut read = |reverse_view, game| {
            settings.gameplay.reverse_view = reverse_view;
            let steering = Steering::read(&controls, &keys, &settings, 1000, game);
            (steering.mouse_tilt, steering.tilt)
        };
        assert_eq!(read(false, Game::K1), (0.0, 0.0));
        // 60 counts are 6 degrees at this speed, and a sixth of that is one.
        let ((mouse, stick), (other_mouse, other_stick)) = (read(false, Game::K2), read(true, Game::K2));
        assert!((mouse - 1.0).abs() < 1e-5 && (other_mouse + 1.0).abs() < 1e-5, "{mouse} {other_mouse}");
        assert_eq!((stick, other_stick), (1.0, -1.0));
    }

    #[test]
    fn a_race_and_a_turret_have_their_own_keys_and_buttons() {
        let mut settings = Settings::default();
        let keys = Keys::new(&TwoDa::read(TABLE.as_bytes()).expect("a table"), &settings);
        let mut controls = Controls::default();
        let mut ride = |events: &[Event], settings: &Settings, game| {
            controls.take_in(events, None, settings, 0.0);
            Riding::read(&controls, &keys, settings, game)
        };
        let events = [Event::KeyDown(W), Event::MouseMoved([7, 3]), Event::KeyDown(CONTROL)];
        let rides = ride(&events, &settings, Game::K1);
        assert_eq!(
            rides,
            Riding { steering: Vec2::Y, mouse: Vec2::new(7.0, -3.0), buttons: vec![MinigameButton::Fire] }
        );
        assert_eq!(ride(&[], &settings, Game::K1).buttons, [], "every press counts once");
        settings.gameplay.reverse_minigames = true;
        let events = [Event::KeyDown(A), Event::MouseMoved([7, 3]), Event::ButtonDown(MouseButton::Right)];
        let turned = Riding { steering: Vec2::new(-1.0, -1.0), mouse: Vec2::new(7.0, 3.0), buttons: Vec::new() };
        assert_eq!(ride(&events, &settings, Game::K1), turned);
    }

    #[test]
    fn a_swoop_of_k2_jumps_with_the_key_and_the_other_button() {
        let settings = Settings::default();
        let keys = Keys::new(&TwoDa::read(TABLE.as_bytes()).expect("a table"), &settings);
        for (event, button) in [
            (Event::KeyDown(CONTROL), MinigameButton::Jump),
            (Event::ButtonDown(MouseButton::Right), MinigameButton::Jump),
            (Event::ButtonDown(MouseButton::Left), MinigameButton::Fire),
            (Event::KeyDown(B), MinigameButton::GiveUp),
        ] {
            let mut controls = Controls::default();
            controls.take_in(&[event], None, &settings, 0.0);
            assert_eq!(Riding::read(&controls, &keys, &settings, Game::K2).buttons, [button], "{event:?}");
        }
    }

    #[test]
    fn the_mouse_turns_the_camera_at_the_edge_or_while_the_player_looks_around() {
        let mut settings = Settings::default();
        settings.mouse.sensitivity = 100;
        let turned = |turn| Steering { turn, ..Steering::default() };
        for (x, turn) in [(0, 1.0), (2, 1.0), (3, 0.0), (997, 0.0), (998, -1.0)] {
            assert_eq!(steer(&[Event::PointerMoved([x, 300])], &settings), turned(turn), "{x}");
        }
        let moved = [Event::MouseMoved([30, 5]), Event::MouseMoved([-10, 5])];
        assert_eq!(steer(&moved, &settings), Steering::default());
        let looks = Steering { mouse: -11.0, is_looking: true, ..Steering::default() };
        assert_eq!(steer(&[&moved[..], &[Event::KeyDown(CONTROL)]].concat(), &settings), looks);
        settings.gameplay.mouse_look = true;
        assert_eq!(steer(&moved, &settings), looks);
        let goes = steer(&[&moved[..], &[Event::ButtonDown(MouseButton::Left)]].concat(), &settings);
        assert_eq!(goes, Steering { movement: Vec2::Y, ..looks });
        assert_eq!(steer(&[&moved[..], &[Event::KeyDown(CONTROL)]].concat(), &settings), Steering::default());
    }
}
