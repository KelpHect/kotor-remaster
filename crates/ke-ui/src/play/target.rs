use ke_frame::{NearbyKind, NearbyView, ObjectId, TargetView};
use ke_math::{Vec2, Vec3};

use super::slot::{Controls, Handled, Reason, Slot, title};
use crate::{Both, Extent, Seen, Spot, Ui};

/// The slots over the target, from the left: attacks, Force powers, grenades.
pub(super) static SLOTS: [Controls; 3] = [
    Controls {
        frame: "BTN_TARGET0",
        icon: "LBL_TARGET0",
        up: "BTN_TARGETUP0",
        down: "BTN_TARGETDOWN0",
        name: Both(48303, 48792),
        key: Some(26),
    },
    Controls {
        frame: "BTN_TARGET1",
        icon: "LBL_TARGET1",
        up: "BTN_TARGETUP1",
        down: "BTN_TARGETDOWN1",
        name: Both(48307, 48807),
        key: Some(28),
    },
    Controls {
        frame: "BTN_TARGET2",
        icon: "LBL_TARGET2",
        up: "BTN_TARGETUP2",
        down: "BTN_TARGETDOWN2",
        name: Both(48311, 48808),
        key: Some(30),
    },
];

const NAME: &str = "LBL_NAME";
const HEALTH: &str = "PB_HEALTH";
/// What lies under the name and the bar.
const GROUNDS: [&str; 2] = ["LBL_NAMEBG", "LBL_HEALTHBG"];
/// Where the pointer is as good as over the target itself (K1 0x00684ed0).
pub(super) const IS_TARGET: [&str; 4] = [NAME, GROUNDS[0], HEALTH, GROUNDS[1]];

/// How far the block stays away from its target and from the edges of its area, and how long it stays where it is after the
/// pointer has left it (K1 0x00685f90).
const DISTANCE: f32 = 32.0;
const STAY: f32 = 0.5;

/// The block with the name of the target, its health and what can be done to it, and the mark on the target.
#[derive(Debug, Default)]
pub(super) struct Block {
    /// Each kind of target has slots of its own, so that the player finds the same actions again (K1 0x0060fc00).
    slots: [[Slot; 3]; 4],
    /// Why nothing came of a press.
    reason: Reason,
    /// Its upper left corner, and how tall it is, since it is there.
    place: Option<(Vec2, f32)>,
    /// How long it still stays where it is.
    stay: f32,
    /// The target of the frame before.
    object: ObjectId,
    /// How long the mark on an enemy still shrinks, once a fight has begun.
    shrinks: Option<f32>,
}

/// What the player did with the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pressed {
    /// Went to another action in a slot.
    Turned,
    /// Used what a slot shows.
    Slot(usize),
}

impl Block {
    /// One of the slots for this kind of target.
    pub(super) fn slot(&mut self, nearby: &NearbyView, number: usize) -> &mut Slot {
        &mut self.slots[group(nearby)][number]
    }

    pub(super) fn reason(&mut self) -> &mut Reason {
        &mut self.reason
    }

    /// The fight is over: the mark comes in again when the next one begins (K1 0x006887d0).
    pub(super) fn forget_fight(&mut self) {
        self.shrinks = None;
    }

    /// Shows the block and hears what the player does with it. `lit` is the slot that a controller has chosen.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        target: Option<(&TargetView, &NearbyView)>,
        lit: Option<usize>,
        is_able: bool,
    ) -> Option<Pressed> {
        let controls = SLOTS.iter().flat_map(|slot| [slot.frame, slot.icon, slot.up, slot.down]);
        let all: Vec<&str> = [NAME, HEALTH].into_iter().chain(GROUNDS).chain(controls).collect();
        let Some((target, nearby)) = target else {
            all.iter().for_each(|tag| ui.hide(tag));
            self.place = None;
            self.object = ObjectId::INVALID;
            return None;
        };
        if self.object != target.object {
            (self.object, self.shrinks) = (target.object, None);
        }
        let group = group(nearby);
        let hovered = ui.hovered().map(str::to_owned);
        let slot_under = SLOTS.iter().position(|slot| hovered.as_ref().is_some_and(|tag| slot.has(tag)));

        let mut pressed = None;
        let has_actions = target.actions.iter().any(|actions| !actions.is_empty());
        for (number, controls) in SLOTS.iter().enumerate() {
            let actions = &target.actions[number];
            match self.slots[group][number].show(ui, controls, actions, is_able) {
                Handled::Not => {}
                Handled::Turned => pressed = Some(Pressed::Turned),
                Handled::Pressed => pressed = Some(Pressed::Slot(number)),
            }
            if !has_actions {
                for tag in [controls.frame, controls.icon, controls.up, controls.down] {
                    ui.hide(tag);
                }
            } else if slot_under == Some(number) || lit == Some(number) {
                ui.light(controls.frame);
            } else {
                // K1 0x006859e0.
                ui.picture(controls.frame, if nearby.is_hostile { "lbl_miscroll_h" } else { "lbl_miscroll_f" });
            }
        }

        let text = self.text(ui, target, group, slot_under.or(lit));
        let bar = match (target.is_poisoned, nearby.is_hostile) {
            (true, _) => "poison_bar",
            (false, true) => "enemy_bar",
            (false, false) => "friend_bar",
        };
        ui.picture(HEALTH, bar);
        ui.progress(HEALTH, target.hit_points, target.max_hit_points);
        ui.name(HEALTH, text.clone());

        // The name makes room for itself, and everything below it moves (K1 0x00685af0).
        let name = ui.home(NAME);
        let height = ui.text_height(NAME, &text);
        ui.text(NAME, text);
        let grown = height - name.height;
        let health = ui.home(HEALTH).moved([0, grown]);
        let frame = ui.home(SLOTS[0].frame).moved([0, grown]);
        let size = [name.width, if has_actions { frame.top + frame.height } else { health.top + health.height }];

        let is_pointed = hovered.as_ref().is_some_and(|tag| all.contains(&tag.as_str()));
        self.stay = if is_pointed { STAY } else { (self.stay - ui.seconds).max(0.0) };
        let size = Vec2::new(size[0] as f32, size[1] as f32);
        let corner = match self.place {
            // Its lower end stays where it is, too.
            Some((corner, height)) if self.stay > 0.0 => Vec2::new(corner.x, corner.y + height - size.y),
            place => {
                let seen = menu_point(ui, nearby).and_then(|point| ui.see(point));
                let area = area(ui);
                let corner = seen.map_or(place.map(|(corner, _)| corner).unwrap_or_default(), |seen| {
                    lie_over(seen, size, area, ui.display)
                });
                clamp(corner, size, area)
            }
        };
        self.place = Some((corner, size.y));

        // The layout has the block in the corner of the display. A place between two units is made up of whole ones and the
        // rest, so that all parts of the block move together.
        let corner = ui.snap(corner);
        let whole = Vec2::new(corner.x.floor(), corner.y.floor());
        for tag in all {
            let home = ui.home(tag);
            let down = if tag == NAME || tag == GROUNDS[0] { 0 } else { grown };
            let home = if down == 0 { Extent { height, ..name } } else { home.moved([0, down]) };
            ui.place(tag, home.moved([whole.x as i32, whole.y as i32]));
            ui.shift(tag, corner - whole);
            ui.raise(tag, super::ABOVE);
        }
        pressed
    }

    /// What the label over the target says: why nothing came of a press, what the slot under the pointer does, or who it is.
    fn text(&mut self, ui: &mut Ui, target: &TargetView, group: usize, slot: Option<usize>) -> String {
        if let Some((reason, _)) = self.reason.text(ui.seconds) {
            return ui.string(reason).to_string();
        }
        match slot.and_then(|slot| self.slots[group][slot].shown(&target.actions[slot])) {
            Some(action) => title(ui, action),
            None => ui.words(&target.name).to_string(),
        }
    }

    /// Marks the target (K1 0x0068a310). While it isn't in sight, an arrow at the edge of the display points to it.
    pub(super) fn mark(&mut self, ui: &mut Ui, nearby: &NearbyView) {
        let is_fighting = ui.game.playing.fight.is_some() && nearby.is_hostile && nearby.kind == NearbyKind::Creature;
        let mut size = size_of_mark(ui, nearby);
        if is_fighting {
            // It comes in from twice its size when the fight begins.
            let left = self.shrinks.map_or(SHRINK, |left| (left - ui.seconds).max(0.0));
            size += (left / SHRINK * LARGEST) as i32 as f32;
            self.shrinks = Some(left);
        }
        let Some(seen) = point(ui, nearby).and_then(|point| ui.see(point)) else { return };
        let side =
            if nearby.is_hostile { ["hostilereticle2", "hostilearrow"] } else { ["friendlyreticle2", "friendlyarrow"] };
        let picture = if is_fighting { "combatreticle" } else { side[0] };
        match around(ui, seen) {
            Around::Inside(place) => draw_mark(ui, picture, place, size, 0.0, 1.0),
            Around::Edge { corner, turn } => {
                let spot = Spot { turn, ..Spot::new(ui.snap(corner), Vec2::splat(ARROW)) };
                ui.draw(side[1], spot);
            }
        }
    }
}

/// The largest mark, for what is nearer than 5 metres; it is that much larger for a moment when a fight begins.
const LARGEST: f32 = 64.0;
const SHRINK: f32 = 0.5;
const ARROW: f32 = 32.0;

/// How large the mark on something is. It gets smaller up to 30 metres away, but on things in K2 only up to 10 (K1 0x0068a310,
/// K2 0x0074fb20).
fn size_of_mark(ui: &Ui, nearby: &NearbyView) -> f32 {
    let is_creature = nearby.kind == NearbyKind::Creature;
    let smallest = if is_creature { 16.0 } else { 32.0 };
    let far = if is_creature { 30.0 } else { ui.of_game(Both(30.0, 10.0)) };
    match nearby.distance {
        ..=5.0 => LARGEST,
        distance if distance >= far => smallest,
        distance => LARGEST - ((distance - 5.0) / (far - 5.0) * (LARGEST - smallest)).trunc(),
    }
}

fn draw_mark(ui: &mut Ui, picture: &str, place: Vec2, size: f32, turn: f32, alpha: f32) {
    let corner = ui.snap(place - Vec2::splat((size / 2.0).trunc()));
    ui.draw(picture, Spot { turn, alpha, ..Spot::new(corner, Vec2::splat(size)) });
}

/// Marks what is under the pointer, unless that is the target (K1 0x006889c0).
pub(super) fn mark_pointed(ui: &mut Ui, nearby: &NearbyView) {
    let Some(seen) = point(ui, nearby).and_then(|point| ui.see(point)) else { return };
    if let Around::Inside(place) = around(ui, seen) {
        let picture = if nearby.is_hostile { "hostilereticle" } else { "friendlyreticle" };
        let size = size_of_mark(ui, nearby);
        draw_mark(ui, picture, place, size, 0.0, 0.5);
    }
}

/// Where the mark of something lies.
enum Around {
    /// In sight, around this point.
    Inside(Vec2),
    /// Out of sight: an arrow at an edge, turned against the clock from one that points to the left.
    Edge { corner: Vec2, turn: f32 },
}

fn around(ui: &mut Ui, Seen { place, is_behind }: Seen) -> Around {
    let area = ui.home("LBL_ARROW_MARGIN");
    let [left, top, width, height] = [area.left, area.top, area.width, area.height].map(|side| side as f32);
    let (right, bottom) = (left + width - ARROW, top + height - ARROW);
    let middle = ui.display.map(|side| (side / 2) as f32);
    let (x, y) = (place.x, place.y);
    // Along the edges the arrow follows the target.
    let beside = |y: f32| match y {
        y if y < top + ARROW => top,
        y if y > bottom => bottom,
        y => y - ARROW / 2.0,
    };
    if is_behind {
        // The camera sees everything behind it mirrored, so the arrow goes to the other side.
        let (corner_x, turn) = if x >= middle[0] { (left, 0.0) } else { (right, 180.0) };
        let corner_y = match y {
            y if y < top + ARROW => bottom,
            y if y > bottom => top,
            y if y >= middle[1] => y - ARROW / 2.0,
            y => ui.display[1] as f32 - (y + ARROW / 2.0),
        };
        return Around::Edge { corner: Vec2::new(corner_x, corner_y), turn };
    }
    if x < left + ARROW {
        Around::Edge { corner: Vec2::new(left, beside(y)), turn: 0.0 }
    } else if x > right {
        Around::Edge { corner: Vec2::new(right, beside(y)), turn: 180.0 }
    } else if y < top + ARROW {
        Around::Edge { corner: Vec2::new(x - ARROW / 2.0, top), turn: 270.0 }
    } else if y > bottom {
        Around::Edge { corner: Vec2::new(x - ARROW / 2.0, bottom), turn: 90.0 }
    } else {
        Around::Inside(place)
    }
}

/// Kinds of targets whose slots remember their actions together (K1 0x0060fc00).
pub(super) fn group(nearby: &NearbyView) -> usize {
    match nearby.kind {
        NearbyKind::Door | NearbyKind::Container => 0,
        NearbyKind::Mine => 1,
        NearbyKind::Creature if nearby.is_hostile => 3,
        NearbyKind::Creature | NearbyKind::Placeable | NearbyKind::Body => 2,
    }
}

/// The head of a creature (K1 0x0060fd80).
pub(super) fn head(ui: &Ui, object: ObjectId) -> Option<Vec3> {
    ui.sight.node(object, "head_g").or_else(|| ui.sight.node(object, "rootdummy"))
}

/// The point of something that its mark lies on (K1 0x0060fd80, 0x00682ff0, 0x0063d560, 0x00691b00).
pub(super) fn point(ui: &Ui, nearby: &NearbyView) -> Option<Vec3> {
    let object = nearby.object;
    match nearby.kind {
        NearbyKind::Creature => head(ui, object),
        NearbyKind::Body => ui.sight.node(object, "rootdummy").or_else(|| ui.sight.middle(object)),
        NearbyKind::Door | NearbyKind::Container | NearbyKind::Placeable | NearbyKind::Mine => {
            ui.sight.node(object, "lookathook").or_else(|| ui.sight.middle(object))
        }
    }
}

/// The point over which the block lies. Over creatures it doesn't follow the head (K1 0x0060ff30).
fn menu_point(ui: &Ui, nearby: &NearbyView) -> Option<Vec3> {
    match nearby.kind {
        NearbyKind::Creature => Some(ui.sight.place(nearby.object)? + Vec3::Z * nearby.height),
        _ => point(ui, nearby),
    }
}

/// Where the block can lie: between the row of buttons at the top and those at the lower left.
fn area(ui: &mut Ui) -> [Vec2; 2] {
    let left = ui.home("LBL_ARROW_MARGIN").left;
    let buttons = ui.home("LBL_MENUBG");
    let (top, bottom) = (buttons.top + buttons.height, ui.home("TB_PAUSE").top);
    [Vec2::new(left as f32, top as f32), Vec2::new((ui.display[0] - left) as f32, bottom as f32)]
}

/// The upper left corner of a block over a point (K1 0x00686090).
fn lie_over(Seen { place, is_behind }: Seen, size: Vec2, [min, max]: [Vec2; 2], display: [i32; 2]) -> Vec2 {
    let middle = display.map(|side| (side / 2) as f32);
    let above = place.y - DISTANCE - size.y;
    let (near_top, near_bottom) = (place.y < min.y + DISTANCE, place.y > max.y - DISTANCE);
    if is_behind {
        let x = if place.x >= middle[0] { min.x } else { max.x - size.x };
        let y = match () {
            () if near_top => max.y - size.y - DISTANCE,
            () if near_bottom => min.y,
            () if place.y < middle[1] => display[1] as f32 - (size.y + place.y + DISTANCE),
            () => above,
        };
        return Vec2::new(x, y);
    }
    let y = match () {
        () if near_top => min.y,
        () if near_bottom => max.y - size.y - DISTANCE,
        () => above,
    };
    Vec2::new(place.x - size.x / 2.0, y)
}

fn clamp(corner: Vec2, size: Vec2, [min, max]: [Vec2; 2]) -> Vec2 {
    corner.min(max - size).max(min)
}
