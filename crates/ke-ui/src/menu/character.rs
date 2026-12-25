use ke_formats::Game;
use ke_frame::{Command, NumberView, PartyCommand, PersonView};

use super::people::{self, People};
use super::{Page, Style, bar};
use crate::creation::follow_levels;
use crate::{Adjust, Answer, Color, Look, Screen, Ui, color, figure};

/// The character sheet (K1 0x006b0e40, K2 0x0084c3a0).
#[derive(Debug, Default)]
pub struct Character {
    people: People,
    /// For how long the page has been open.
    seconds: f32,
    /// How many degrees the player has turned the figure, and how long until it turns on while it is held.
    turn: f32,
    wait: f32,
}

/// The abilities in the order of [`PersonView::abilities`], by the end of the tags of their labels.
const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
/// The saving throws in the order of [`PersonView::saves`].
const SAVES: [&str; 3] = ["LBL_FORTITUDE_STAT", "LBL_REFLEX_STAT", "LBL_WILL_STAT"];

/// While the button is held on the figure it turns by this many degrees each time (K1 0x006aed90).
const TURN: f32 = 10.0;
const TURN_SECONDS: f32 = 0.1;

/// Texts by their places in the table of all texts: whether to go up by itself from this level to that one, and the dark
/// side of the Force.
const ASK_LEVEL_UP: u32 = 36811;
const DARK_SIDE: u32 = 41890;

/// What the classes of K2 get for being as light or as dark as one can be, by the places of the texts that say so: first
/// guardians and what becomes of them, then consulars, then sentinels.
const MASTERIES: [([u8; 3], [u32; 2]); 3] =
    [([3, 11, 14], [114_161, 114_164]), ([4, 12, 15], [114_163, 114_166]), ([5, 13, 16], [114_162, 114_165])];

/// The color of a number that something changes (K1 0x006aecd0).
fn color(change: i32) -> Color {
    match change {
        1.. => color::OWNED,
        0 => color::PLAIN,
        _ => color::REFUSED,
    }
}

fn show(ui: &mut Ui, tag: &str, number: NumberView) {
    ui.text(tag, number.value.to_string());
    ui.color(tag, color(number.change));
}

/// Who this is, and which effects are at work (K1 0x006afda0).
fn show_head(ui: &mut Ui, person: &PersonView) {
    let name = ui.words(&person.name);
    ui.text("LBL_NAME", name);
    let classes = ui.table("classes");
    // The newest class comes first.
    let mut lines = person.classes.iter().rev();
    for number in 1..=2 {
        let line = lines.next();
        let name = line.and_then(|line| {
            let table = classes.as_ref()?;
            Some(ui.string(table.int(line.class.into(), table.column("name"))? as u32))
        });
        ui.text(&format!("LBL_CLASS{number}"), name.unwrap_or_default());
        ui.text(&format!("LBL_LEVEL{number}"), line.map(|line| line.level.to_string()).unwrap_or_default());
    }
    let table = ui.table("effecticon");
    for number in 1..=10 {
        let tag = format!("LBL_GOOD{number}");
        let icon = person.effects.get(number - 1).and_then(|effect| {
            let table = table.as_ref()?;
            table.text((*effect).into(), table.column("iconresref"))
        });
        match icon {
            Some(icon) => ui.picture(&tag, icon),
            None => ui.hide(&tag),
        }
    }
    if person.effects.len() <= 10 {
        ui.hide("LBL_MORE");
    }
}

/// What the alignment gives the class.
fn show_mastery(ui: &mut Ui, person: &PersonView) {
    let class = person.classes.last().filter(|_| person.mastery).map(|line| line.class);
    match MASTERIES.iter().find(|(classes, _)| class.is_some_and(|class| classes.contains(&class))) {
        Some((_, [light, dark])) => {
            let text = ui.string(if person.alignment == 0 { *dark } else { *light });
            ui.text("LBL_FORCEMASTERY", text);
        }
        None => ui.hide("LBL_FORCEMASTERY"),
    }
}

/// Fills the sheet (K1 0x006afda0, K2 0x0084e6f0). Name and classes stand elsewhere in K2.
fn show_person(ui: &mut Ui, person: &PersonView) {
    match ui.game() {
        Game::K1 => show_head(ui, person),
        Game::K2 => show_mastery(ui, person),
    }

    ui.text("LBL_VITALITY_STAT", format!("{}/{}", person.hit_points.value, person.max_hit_points));
    ui.color("LBL_VITALITY_STAT", color(person.hit_points.change));
    match person.force_points {
        Some(points) => {
            ui.text("LBL_FORCE_STAT", format!("{}/{}", points.value, person.max_force_points));
            ui.color("LBL_FORCE_STAT", color(points.change));
        }
        None => {
            ui.hide("LBL_FORCE");
            ui.hide("LBL_FORCE_STAT");
        }
    }
    show(ui, "LBL_DEFENSE_STAT", person.defence);
    for (tag, ability) in ABILITIES.into_iter().zip(&person.abilities) {
        show(ui, &format!("LBL_{tag}"), ability.score);
        let tag = format!("LBL_{tag}_MOD");
        let modifier = ability.modifier;
        ui.text(&tag, if modifier.value > 0 { format!("+{}", modifier.value) } else { modifier.value.to_string() });
        ui.color(&tag, color(modifier.change));
    }
    for (tag, save) in SAVES.into_iter().zip(person.saves) {
        show(ui, tag, save);
    }
    ui.text("LBL_EXPERIENCE_STAT", person.experience.to_string());
    match person.next_level {
        Some(experience) => ui.text("LBL_NEEDED_XP", experience.to_string()),
        None => {
            ui.hide("LBL_NEEDED_XP");
            ui.hide("LBL_NEXT_LEVEL");
        }
    }
    // The light side is at the top.
    ui.slider("SLD_ALIGN", 100 - i32::from(person.alignment));
    ui.disable("SLD_ALIGN");
    let name = ui.string(DARK_SIDE);
    ui.name("SLD_ALIGN", name);
}

impl Character {
    fn show_figure(&mut self, ui: &mut Ui, person: &PersonView) {
        self.seconds += ui.seconds;
        // The right mouse button turns it the other way (K1 0x0067e830).
        let step = if ui.is_held("BTN_3DCHAR") {
            -TURN
        } else if ui.is_right_held("BTN_3DCHAR") {
            TURN
        } else {
            0.0
        };
        self.wait = if step == 0.0 { 0.0 } else { self.wait - ui.seconds };
        while step != 0.0 && self.wait <= 0.0 {
            self.wait += TURN_SECONDS;
            self.turn += step;
        }
        let name = ui.words(&person.name);
        ui.name("BTN_3DCHAR", name);
        if let Some(figure) = &person.figure {
            let clip = figure::stance(&person.tag, person.alignment, self.seconds);
            let stage = figure::stage(figure, &person.tag, person.alignment, vec![clip], self.seconds, self.turn);
            ui.stage("LBL_3DCHAR", stage);
        }
    }

    /// Asks whether somebody should take his next levels by himself, or lets him do it (K1 0x006b0cb0).
    fn level_up_by_itself(ui: &mut Ui, person: &PersonView) {
        if ui.answer() == Some(Answer::Yes) {
            ui.command(Command::Party(PartyCommand::LevelUp(person.object)));
        } else if ui.pressed("BTN_AUTO") {
            let level: u8 = person.classes.iter().map(|class| class.level).sum();
            let question = ui.phrase(ASK_LEVEL_UP, &[&level.to_string(), &person.possible_level.to_string()]);
            ui.ask(question);
        }
    }
}

impl Screen for Character {
    fn look(&self) -> Look {
        Look {
            first: "",
            fleeting: &["BTN_AUTO", "BTN_LEVELUP", "BTN_EXIT", "BTN_SCRIPTS"],
            takes_tab: true.into(),
            ..bar::look("character")
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        bar::adjust(layout);
        people::adjust(layout);
        for number in 1..=10 {
            layout.as_label(&format!("LBL_GOOD{number}"));
        }
        for tag in ["LBL_LIGHT", "LBL_DARK"] {
            layout.outline(tag);
        }
        for tag in ["BTN_AUTO", "BTN_LEVELUP"] {
            layout.pulse_text(tag);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        follow_levels(ui);
        self.people.choose(ui);
        if let Some(person) = self.people.person(ui) {
            show_person(ui, person);
            self.show_figure(ui, person);
            // Only the leader goes up, so not somebody who is only looked at (K1 0x006afda0).
            let is_leader = People::default().person(ui).is_some_and(|leader| leader.object == person.object);
            if person.can_level_up && is_leader {
                Self::level_up_by_itself(ui, person);
                if ui.pressed("BTN_LEVELUP") {
                    ui.command(Command::LevelUp(person.object));
                }
            } else {
                ui.hide("BTN_AUTO");
                ui.hide("BTN_LEVELUP");
            }
        }
        if ui.has("BTN_SCRIPTS")
            && let (true, Some(leader)) = (ui.pressed("BTN_SCRIPTS"), game.menu.people.first())
        {
            ui.open(Style::new(leader));
        }
        if !bar::run(ui, Page::Character) {
            bar::leave(ui, "BTN_EXIT");
        }
    }
}
