use ke_formats::Game;
use ke_frame::{Command, MemberMark, MenuView, ObjectId, PersonView};

use super::foot::OTHERS;
use crate::{Adjust, Sound, Ui, keys};

/// Whose page is shown, and the portraits of others who could be shown instead.
///
/// Away from home the pages are always those of the leader, and a portrait gives somebody else the lead. At home it only
/// changes the page. In K2 a portrait always does the first, and everybody who is at home can only be seen on one page.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct People {
    /// Who is shown at home, if not the character that the player made.
    shown: Option<ObjectId>,
    /// Who has the first portrait at home, once the player has moved them.
    first: Option<ObjectId>,
}

/// The two portraits, and the arrows that move them on.
const PORTRAITS: [&str; 2] = ["BTN_CHANGE1", "BTN_CHANGE2"];
const LEFT: &str = "BTN_CHARLEFT";
const RIGHT: &str = "BTN_CHARRIGHT";

/// "Change Character".
const CHANGE: u32 = 38693;

/// Turns the arrow for the other direction, and lights the buttons only while the pointer is over them (such as K1
/// 0x006ba980).
pub(super) fn adjust(layout: &mut Adjust) {
    if layout.game() == Game::K1 {
        PORTRAITS.into_iter().chain([LEFT, RIGHT]).for_each(|tag| layout.fleeting(tag));
        layout.turn(RIGHT, 180.0);
    }
}

/// The hit points of somebody. When they are too long for a line, they get a place to break (K1 0x006b9970).
pub(super) fn show_points(ui: &mut Ui, tag: &str, person: &PersonView) {
    let (now, most) = (person.hit_points.value, person.max_hit_points);
    let text = format!("{now}/{most}");
    let is_one_line = ui.text_height(tag, &text) <= ui.text_height(tag, "0");
    ui.text(tag, if is_one_line { text } else { format!("{now}/ {most}") });
}

/// Hides everything that leads to somebody else.
pub(super) fn hide(ui: &mut Ui) {
    hide_portraits(ui);
    ui.hide(LEFT);
    ui.hide(RIGHT);
}

pub(super) fn hide_portraits(ui: &mut Ui) {
    for tag in PORTRAITS {
        ui.hide(tag);
    }
}

/// The member of the party that leads when the player asks for the next one, or with 2 for the one after it. The dead don't
/// count (K1 0x005f7960, K2 0x00740b80).
fn next_leader(ui: &Ui, steps: usize) -> Option<ObjectId> {
    let party = &ui.game.party;
    let others = party.iter().cycle().skip(1).take(3 * party.len());
    let next = others.filter(|member| member.hit_points > 0).nth(steps - 1)?;
    Some(next.object).filter(|next| *next != party[0].object)
}

impl People {
    /// The place of the shown person in [`MenuView::people`].
    fn place(self, menu: &MenuView) -> usize {
        let is_shown = |person: &PersonView| Some(person.object) == self.shown;
        if menu.is_home { menu.people.iter().position(is_shown).unwrap_or(0) } else { 0 }
    }

    /// Whose page is shown.
    pub fn person<'v>(self, ui: &Ui<'v>) -> Option<&'v PersonView> {
        let menu = &ui.game.menu;
        match ui.game() {
            Game::K1 => menu.people.get(self.place(menu)),
            Game::K2 => {
                let wanted = self.shown.or(ui.game.party.first().map(|leader| leader.object));
                menu.people.iter().find(|person| Some(person.object) == wanted).or(menu.people.first())
            }
        }
    }

    /// Shows the next one of those who are at home, or with -1 the one before (K2 0x008ab060, 0x008aaea0).
    pub fn step(&mut self, ui: &mut Ui, step: isize) {
        let people = &ui.game.menu.people;
        let place = people.iter().position(|person| Some(person.object) == self.shown).unwrap_or(0) as isize;
        let next = (place + step).rem_euclid(people.len().max(1) as isize) as usize;
        self.shown = people.get(next).map(|next| next.object);
    }

    /// Those who have the portraits now. The two come after the shown person, or after the one that the player has moved to
    /// the first place, and nobody is there twice.
    fn portraits(self, menu: &MenuView) -> [Option<&PersonView>; 2] {
        let people = &menu.people;
        let place = self.place(menu);
        let first = people.iter().position(|person| menu.is_home && Some(person.object) == self.first);
        let start = first.unwrap_or(place + 1);
        let mut ring = (0..people.len()).map(|step| (start + step) % people.len()).filter(|other| *other != place);
        [ring.next(), ring.next()].map(|other| other.map(|other| &people[other]))
    }

    /// Moves the portraits by one, forwards or backwards (K1 0x006b60f0, 0x006b6370).
    fn move_on(&mut self, menu: &MenuView, step: isize) {
        let place = self.place(menu);
        let [Some(first), Some(_)] = self.portraits(menu) else { return };
        let others: Vec<ObjectId> = menu
            .people
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != place)
            .map(|(_, person)| person.object)
            .collect();
        let first = others.iter().position(|other| *other == first.object).unwrap_or(0) as isize;
        self.first = Some(others[(first + step).rem_euclid(others.len() as isize) as usize]);
    }

    /// Shows the portraits and goes to somebody else when the player asks for it. Says whether he did.
    pub fn choose(&mut self, ui: &mut Ui) -> bool {
        match ui.game() {
            Game::K1 => self.choose_in_k1(ui),
            Game::K2 => choose_leader(ui),
        }
    }

    fn choose_in_k1(&mut self, ui: &mut Ui) -> bool {
        let game = ui.game;
        let menu = &game.menu;
        let name = ui.string(CHANGE);
        let companions = menu.companions.iter().flatten().count();
        for (tag, step) in [(LEFT, -1), (RIGHT, 1)] {
            ui.name(tag, name.clone());
            // Away from home the original shows them although they do nothing there.
            if menu.is_home && companions <= 2 {
                ui.hide(tag);
            } else if ui.pressed(tag) && menu.is_home {
                self.move_on(menu, step);
            }
        }
        let is_key = ui.action(keys::CHANGE_LEADER) && !ui.is_shift_down;
        let mut chosen = is_key.then_some(1);
        let portraits = self.portraits(menu);
        for (number, tag) in PORTRAITS.into_iter().enumerate() {
            let Some(person) = portraits[number] else {
                ui.hide(tag);
                continue;
            };
            ui.picture(tag, &person.portrait);
            let whose = ui.words(&person.name);
            ui.name(tag, format!("{name}: {whose}"));
            let explanation = if number == 0 { ui.with_key(&name, keys::CHANGE_LEADER) } else { name.to_string() };
            ui.tooltip(tag, explanation);
            if ui.pressed(tag) {
                chosen = Some(number + 1);
            }
        }
        let Some(number) = chosen else { return false };
        if !menu.is_home {
            let Some(member) = next_leader(ui, number) else { return false };
            ui.command(Command::Lead { member });
        } else if is_key {
            let next = (self.place(menu) + 1) % menu.people.len().max(1);
            self.shown = menu.people.get(next).map(|person| person.object);
        } else {
            let Some(person) = portraits[number - 1] else { return false };
            self.shown = Some(person.object);
            // The other portrait keeps its place (K1 0x006ba820).
            let first = portraits[if number == 1 { 1 } else { 0 }];
            self.first = first.filter(|_| companions > 2).map(|person| person.object);
        }
        ui.play(Sound::ENTER);
        true
    }
}

/// Shows the other two of the party beside the leader, and lets one of them lead when the player asks for it (K2 0x00756b70,
/// 0x00760050). Says whether he did.
fn choose_leader(ui: &mut Ui) -> bool {
    let name = ui.string(CHANGE);
    let is_key = ui.action(keys::CHANGE_LEADER) && !ui.is_shift_down;
    let mut chosen = is_key.then_some(1);
    for (number, end) in OTHERS.into_iter().enumerate() {
        let [face, ground, level_up, button] =
            ["LBL_CHAR", "LBL_BACK", "LBL_LEVELUP", "BTN_CHANGE"].map(|tag| format!("{tag}{end}"));
        let Some(member) = ui.game.party.get(number + 1) else {
            [face, ground, level_up, button].iter().for_each(|tag| ui.hide(tag));
            continue;
        };
        ui.picture(&face, member.portrait.as_str());
        if member.mark != MemberMark::LevelUp {
            ui.hide(&level_up);
        }
        let whose = ui.words(&member.name);
        ui.name(&button, format!("{name}: {whose}"));
        let explanation = if number == 0 { ui.with_key(&name, keys::CHANGE_LEADER) } else { name.to_string() };
        ui.tooltip(&button, explanation);
        if ui.pressed(&button) {
            chosen = Some(number + 1);
        }
    }
    let Some(member) = chosen.and_then(|steps| next_leader(ui, steps)) else { return false };
    ui.command(Command::Lead { member });
    ui.play(Sound::ENTER);
    true
}
