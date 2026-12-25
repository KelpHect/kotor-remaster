use std::mem;

use ke_formats::ResRef;
use ke_frame::{Command, MapNoteView, MapView, ObjectId, Rect};
use ke_math::Vec2;

use super::{Page, PartySelection, bar, lessons};
use crate::{Adjust, Answer, Look, Screen, Sound, Spot, Ui, color, keys};

/// The map of the area (K1 0x00694d50).
#[derive(Debug, Default)]
pub struct Map {
    /// The note that is read.
    note: Option<ObjectId>,
    /// The note under the pointer.
    hovered: Option<ObjectId>,
    /// Whether the player is asked if he wants to go home.
    asks: bool,
}

const MAP: &str = "LBL_Map";

/// Width and height of the pictures of maps, which are wider than their place.
const PICTURE: Vec2 = Vec2::new(512.0, 256.0);
/// The part of them that is a map.
const SIZE: Vec2 = Vec2::new(440.0, 256.0);

/// Half the width of the signs on the map: a note, the note that is read, a companion and the leader (K1 0x006943d0).
const NOTE: f32 = 7.0;
const READ_NOTE: f32 = 10.0;
const COMPANION: f32 = 8.0;
const LEADER: f32 = 16.0;

/// Texts by their places in the table of all texts.
mod texts {
    pub const NOTE: u32 = 349;
    pub const NO_WAY_HOME: u32 = 38550;
    pub const NOT_NOW: u32 = 38451;
}

/// A square around a place on the map.
fn around(place: [i32; 2], half: f32) -> Rect {
    let middle = Vec2::new(place[0] as f32, place[1] as f32);
    Rect::new(middle - Vec2::splat(half), middle + Vec2::splat(half))
}

/// Hides what nobody has seen: each cell lies on a corner of the grid, and its picture covers four of them (K1 0x006943d0).
fn cover(map: &MapView, mut hide: impl FnMut(Rect)) {
    let [columns, rows] = map.cells;
    if columns == 0 || rows == 0 {
        return;
    }
    let cell = Vec2::new(SIZE.x / columns as f32, SIZE.y / rows as f32);
    for (number, _) in map.seen.iter().enumerate().filter(|(_, is_seen)| !**is_seen) {
        let (column, row) = (number as u32 % (columns + 1), number as u32 / (columns + 1));
        let corner = Vec2::new(column as f32 * cell.x, row as f32 * cell.y);
        hide(Rect::new(corner - 2.0 * cell, corner + 2.0 * cell));
    }
}

fn note_text(ui: &mut Ui, note: Option<&MapNoteView>) -> String {
    let name = ui.string(texts::NOTE);
    note.map_or_else(|| name.to_string(), |note| format!("{name}: {}", ui.words(&note.text)))
}

impl Map {
    fn show_map(&self, ui: &mut Ui, map: &MapView) {
        let window = ui.home(MAP);
        let corner = Vec2::new(window.left as f32, window.top as f32);
        let on_map =
            |place: Rect| Spot { window: Some(window), ..Spot::new(corner + place.min, place.max - place.min) };
        let whole = on_map(Rect::new(Vec2::ZERO, PICTURE));
        let Some(picture) = &map.picture else { return ui.draw("lbl_mapm28aa", whole) };
        ui.draw(picture, whole);
        cover(map, |place| ui.draw("blackdot", on_map(place)));
        for note in &map.notes {
            let is_read = Some(note.object) == self.note;
            let is_lit = is_read || Some(note.object) == self.hovered;
            let spot = on_map(around(note.place, if is_read { READ_NOTE } else { NOTE }));
            ui.draw("whitetarget", Spot { color: if is_lit { color::LIT } else { color::PLAIN }, ..spot });
        }
        let mut members = map.members.iter().copied();
        let leader = members.next().flatten();
        for companion in members.flatten() {
            ui.draw("lbl_mapcircle", Spot { color: color::WARNING, ..on_map(around(companion, COMPANION)) });
        }
        if let Some(leader) = leader {
            // The picture points up.
            ui.draw("mm_barrow", Spot { turn: map.heading - 90.0, ..on_map(around(leader, LEADER)) });
        }
    }

    /// Goes through the notes with the pointer, the buttons beside their text and the keys that point up and down.
    fn choose_note(&mut self, ui: &mut Ui, map: &MapView) {
        let count = map.notes.len();
        // The last one of the list is read first.
        let read = map.notes.iter().position(|note| Some(note.object) == self.note).unwrap_or(count.saturating_sub(1));
        self.note = map.notes.get(read).map(|note| note.object);
        let hovered = ui.pointer_on(MAP).and_then(|[x, y]| {
            let point = Vec2::new(x as f32, y as f32);
            // The one that is read is larger and comes first (K1 0x00693300).
            let is_at = |number: usize, half: f32| {
                let [x, y] = map.notes[number].place;
                let way = point - Vec2::new(x as f32, y as f32);
                way.x.abs() <= half && way.y.abs() <= half
            };
            Some(read)
                .filter(|read| *read < count && is_at(*read, READ_NOTE))
                .or_else(|| (0..count).find(|number| *number != read && is_at(*number, NOTE)))
        });
        let hovered = hovered.map(|number| map.notes[number].object);
        if hovered.is_some() && hovered != self.hovered {
            ui.play(Sound::ENTER);
        }
        self.hovered = hovered;
        if hovered.is_some() && ui.pressed(MAP) {
            ui.play(Sound::CLICK);
            self.note = hovered;
        }
        for (button, key, step) in [("BTN_UP", keys::UP, count.saturating_sub(1)), ("BTN_DOWN", keys::DOWN, 1)] {
            let next = map.notes.get((read + step) % count.max(1));
            let name = note_text(ui, next);
            ui.name(button, name);
            if ui.pressed(button) || ui.key() == Some(key) {
                self.note = next.map(|note| note.object);
            }
        }
    }

    /// The way to the party selection and the way home (K1 0x00693bc0, 0x00692bc0).
    fn leave_area(&mut self, ui: &mut Ui, map: &MapView) -> bool {
        if map.choice_refusal.is_some() {
            ui.color("BTN_PRTYSLCT", color::DISABLED);
        }
        let label = ui.string(map.way_home.unwrap_or(texts::NO_WAY_HOME));
        ui.text("BTN_RETURN", label);
        if map.way_home_question.is_none() {
            ui.color("BTN_RETURN", color::DISABLED);
        }
        if ui.pressed("BTN_PRTYSLCT") {
            match map.choice_refusal {
                Some(refusal) => {
                    let refusal = ui.string(refusal);
                    ui.tell(refusal);
                }
                None => ui.open(PartySelection::default()),
            }
        }
        if ui.pressed("BTN_RETURN") && !ui.teach(lessons::WAY_HOME) {
            match map.way_home_question {
                Some(question) => {
                    let question = ui.string(question);
                    ui.ask(question);
                    self.asks = true;
                }
                None => {
                    let refusal = ui.string(map.choice_refusal.unwrap_or(texts::NOT_NOW));
                    ui.tell(refusal);
                }
            }
        }
        ui.answer().filter(|_| mem::take(&mut self.asks)) == Some(Answer::Yes)
    }
}

impl Screen for Map {
    fn look(&self) -> Look {
        Look {
            first: "",
            fleeting: &["BTN_UP", "BTN_DOWN", "BTN_PRTYSLCT", "BTN_RETURN", "BTN_EXIT"],
            ..bar::look("map")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        if ui.is_first {
            ui.teach(lessons::MAP);
        }
        if let Some(map) = &game.map {
            let area = ui.words(&map.area);
            ui.text("LBL_Area", area);
            self.choose_note(ui, map);
            let note = map.notes.iter().find(|note| Some(note.object) == self.note);
            let text = if note.is_some() { note_text(ui, note) } else { String::new() };
            ui.text("LBL_MapNote", text);
            self.show_map(ui, map);
            if self.leave_area(ui, map) {
                bar::close(ui);
                if let Some(script) = ResRef::new("k_sup_gohawk") {
                    ui.command(Command::RunScript { script, object: ObjectId::INVALID });
                }
                return;
            }
        }
        if !bar::run(ui, Page::Map) {
            bar::leave(ui, "BTN_EXIT");
        }
    }
}
