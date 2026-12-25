use ke_math::Vec2;

use crate::{Both, Extent, Spot, Ui};

const VIEW: &str = "LBL_MAPVIEW";
const ARROW: &str = "LBL_ARROW";
const BORDER: &str = "LBL_MAPBORDER";
pub(super) const BUTTON: &str = "BTN_MINIMAP";

/// Width and height of the picture of an area, and of the part of it that is the map.
const PICTURE: Vec2 = Vec2::new(512.0, 256.0);
const MAP: Both<Vec2> = Both(Vec2::new(440.0, 256.0), PICTURE);

/// The size in which the game gives places on the map. The page of K2 has it larger (K2 0x00750790).
const GIVEN: Both<Vec2> = Both(Vec2::new(440.0, 256.0), Vec2::new(588.0, 294.0));

/// Whether the small map is there.
pub(super) fn is_shown(ui: &Ui) -> bool {
    let is_wanted = ui.program.settings.feedback.mini_map;
    is_wanted && ui.game.map.as_ref().is_some_and(|map| map.picture.is_some() && !map.is_jammed)
}

/// The map in the corner: the part of it around the leader, and an arrow that points where the camera looks (K1
/// 0x0068ab10, K2 0x00750790). What nobody has seen yet lies under dark dots, each as large as four cells of the map (0x00688100).
pub(super) fn show(ui: &mut Ui) {
    let map = ui.game.map.as_ref().filter(|_| is_shown(ui));
    let Some((map, picture)) = map.and_then(|map| Some((map, map.picture.as_ref()?))) else {
        ui.hide(BORDER);
        ui.hide(BUTTON);
        return;
    };
    // The window is as tall as it is wide, whatever the layout says.
    let view = ui.home(VIEW);
    let window = Extent { height: view.width, ..view };
    let whole = ui.of_game(MAP);
    let by = whole / ui.of_game(GIVEN);
    let [across, down] = map.members.first().copied().flatten().unwrap_or_default();
    let (across, down) = ((across as f32 * by.x) as i32, (down as f32 * by.y) as i32);
    let corner = Extent::new(view.left + view.width / 2 - across, view.top + view.height / 2 - down, 0, 0);
    let corner = Vec2::new(corner.left as f32, corner.top as f32);
    let spot =
        |min: Vec2, size: Vec2| Spot { window: Some(window), level: super::BELOW, ..Spot::new(corner + min, size) };
    // The original lets the picture go on below itself, where the map has ended.
    for min in [Vec2::ZERO, Vec2::new(0.0, PICTURE.y)] {
        ui.draw(picture, spot(min, PICTURE));
    }

    let [columns, rows] = map.cells;
    if columns > 0 && rows > 0 {
        let cell = Vec2::new(whole.x / columns as f32, whole.y / rows as f32);
        let dot = 4.0 * cell;
        // The cells whose dots reach into the window.
        let near = |from: i32, length: i32, corner: f32, cell: f32, count: u32| {
            let first = ((from as f32 - corner) / cell - 2.0).ceil().max(0.0) as u32;
            let last = (((from + length) as f32 - corner) / cell + 2.0).floor();
            first..(last + 1.0).clamp(0.0, count as f32 + 1.0) as u32
        };
        for row in near(window.top, window.height, corner.y, cell.y, rows) {
            for column in near(window.left, window.width, corner.x, cell.x, columns) {
                if !map.seen.get((row * (columns + 1) + column) as usize).copied().unwrap_or(true) {
                    let middle = Vec2::new(column as f32 * cell.x, row as f32 * cell.y);
                    ui.draw("blackdot", spot(middle - dot / 2.0, dot));
                }
            }
        }
    }

    let arrow = ui.home(ARROW);
    let place = Extent {
        left: view.left + (view.width - arrow.width) / 2,
        top: view.top + (view.height - arrow.height) / 2,
        ..arrow
    };
    // Against the clock from the north (K1 0x004aa0f0).
    let forward = ui.sight.camera().map(|camera| camera.forward).unwrap_or_default();
    let heading = if forward.x == 0.0 && forward.y == 0.0 { 0.0 } else { (-forward.x).atan2(forward.y).to_degrees() };
    let turn = heading + f32::from(map.turn);
    ui.draw(
        ui.of_game(Both("mm_barrow", "mm_barrow_p")),
        Spot { window: Some(window), level: super::BELOW, turn, ..place.into() },
    );
}
