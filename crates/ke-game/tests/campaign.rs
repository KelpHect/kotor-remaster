//! The companions of both games with the player's own files: who they are when the player meets them, that they travel along,
//! and that they grow.

mod common;

use common::{Code, Play, begin, install, load, resref};
use ke_formats::{Game, Install};
use ke_frame::{Command, MenuView, ObjectId, PartyCommand, PersonView};
use ke_game::area::Destination;
use ke_game::{Output, module, view};
use ke_script::{Action, Fault};

/// The templates of the companions, by their numbers.
const FIRST: [&str; 9] =
    ["p_bastilla", "p_cand", "p_carth", "p_hk47", "p_jolee", "p_juhani", "p_mission", "p_t3m4", "p_zaalbar"];
const SECOND: [&str; 12] = [
    "p_atton",
    "p_baodur",
    "p_mand",
    "p_g0t0",
    "p_handmaiden",
    "p_hk47",
    "p_kreia",
    "p_mira",
    "p_t3m4",
    "p_visas",
    "p_hanharr",
    "p_disciple",
];

/// A campaign in which the player has met everybody.
struct Tour {
    install: Install,
    play: Play,
}

impl Tour {
    fn new(variable: &str, module: &str, templates: &[&str]) -> Self {
        let install = install(variable);
        let content = load(&install, module);
        let world = begin(&content, module);
        let mut this = Self { install, play: Play { world, content, output: Output::recording() } };
        this.go_on(2);
        for (number, template) in templates.iter().enumerate() {
            let code = Code::new().string(template).int(number as i32).call(Action::AddAvailableNPCByTemplate);
            this.run(code.call(Action::PrintInteger));
            assert_eq!(this.play.output.printed, ["1"], "{template}");
        }
        this
    }

    /// Runs a script on the player's character.
    fn run(&mut self, code: Code) {
        self.play.script("tour", code.end());
        let object = self.play.world.party.player;
        self.step(vec![Command::RunScript { script: resref("tour"), object }]);
    }

    /// Makes a step. Every script has to run without a fault, apart from actions that nobody has written yet.
    fn step(&mut self, commands: Vec<Command>) {
        self.play.step_with(commands);
        for error in &self.play.output.failed {
            assert!(matches!(error.fault, Fault::Refused(_)), "{}: {error}", self.play.world.module.name);
        }
    }

    /// Plays on for some seconds.
    fn go_on(&mut self, seconds: usize) {
        (0..seconds * 60).for_each(|_| self.step(Vec::new()));
    }

    /// Travels to another module.
    fn go(&mut self, module: &str) {
        self.play.content = load(&self.install, module);
        let destination = Destination::entry(resref(module));
        module::open(&mut self.play.world, &self.play.content, &destination).expect("the module opens");
        self.go_on(1);
    }

    /// Lets the player choose who comes along when a script asks him.
    fn choose(&mut self, companions: &[u8]) {
        let code = Code::new().int(-1).int(-1).string("");
        let count = if self.play.content.game() == Game::K1 { 3 } else { 4 };
        let code = if count == 3 { code } else { Code::new().int(0).with_call(code) };
        self.run(code.call_with(Action::ShowPartySelectionGUI, count));
        self.step(vec![Command::Party(PartyCommand::Choose(companions.to_vec()))]);
        assert_eq!(self.play.world.party.members().len(), 1 + companions.len());
    }

    fn menu(&self) -> std::sync::Arc<MenuView> {
        view(&self.play.world, &self.play.content, &self.play.output).menu
    }

    fn companion(&self, number: u8) -> PersonView {
        let menu = self.menu();
        menu.people.iter().find(|person| person.companion == Some(number)).expect("it is there").clone()
    }
}

/// What a companion wears, by the places of the page for equipment.
fn worn(person: &PersonView) -> Vec<Option<String>> {
    person.places.iter().map(|place| Some(place.worn.as_ref()?.icon.clone())).collect()
}

/// Everybody can come along, is somebody with a class and a name, and is the same in the next module.
fn everybody_travels_along(variable: &str, modules: [&str; 2], templates: &[&str]) {
    let mut tour = Tour::new(variable, modules[0], templates);
    let known = tour.menu();
    let known = known.companions.iter().map(|companion| companion.as_ref().expect("everybody is known"));
    assert!(known.clone().all(|companion| companion.level > 0 && companion.is_selectable && !companion.is_member));
    assert_eq!(known.count(), templates.len());
    let pairs = (0..templates.len() as u8).step_by(2).map(|first| [first, (first + 1) % templates.len() as u8]);
    for (number, pair) in pairs.enumerate() {
        tour.choose(&pair);
        let before = pair.map(|companion| tour.companion(companion));
        for person in &before {
            assert_eq!(person.hit_points.value, person.max_hit_points, "{}", person.tag);
        }
        tour.go(modules[(number + 1) % 2]);
        tour.go_on(3);
        for old in before {
            let new = tour.companion(old.companion.expect("a companion"));
            assert!(new.object != old.object && new.object != ObjectId::INVALID);
            assert_eq!((&new.tag, &new.classes, worn(&new)), (&old.tag, &old.classes, worn(&old)));
        }
    }
}

/// Everybody takes all levels there are, one after the other, with the choices that the game recommends.
fn everybody_grows(variable: &str, module: &str, templates: &[&str], levels: [u8; 2]) {
    let mut tour = Tour::new(variable, module, templates);
    for number in 0..templates.len() as u8 {
        tour.choose(&[number]);
        let mut before = tour.companion(number);
        for level in levels[0]..=levels[1] {
            let object = tour.play.world.objects.get_mut(before.object).expect("it is there");
            let rules = tour.play.content.rules().expect("whole tables");
            object.creature_mut().expect("a creature").sheet.experience = rules.experience_after(level - 1);
            tour.step(vec![Command::Party(PartyCommand::LevelUp(before.object))]);
            let after = tour.companion(number);
            let level_of = |person: &PersonView| person.classes.iter().map(|class| class.level).sum::<u8>();
            if level_of(&before) >= level {
                continue;
            }
            assert_eq!(level_of(&after), level, "{}", after.tag);
            assert!(after.max_hit_points > before.max_hit_points, "{} at level {level}", after.tag);
            let ranks = |person: &PersonView| person.skills.iter().map(|skill| skill.rank).sum::<i32>();
            assert!(ranks(&after) >= ranks(&before) && after.feats.len() >= before.feats.len());
            before = after;
        }
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everybody_of_the_first_game_travels_along() {
    everybody_travels_along("KOTOR_INSTALL", ["tat_m17aa", "kas_m22aa"], &FIRST);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn everybody_of_the_second_game_travels_along() {
    everybody_travels_along("KOTOR2_INSTALL", ["303nar", "601dan"], &SECOND);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everybody_of_the_first_game_grows() {
    everybody_grows("KOTOR_INSTALL", "tar_m02aa", &FIRST, [2, 20]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn everybody_of_the_second_game_grows() {
    everybody_grows("KOTOR2_INSTALL", "301nar", &SECOND, [2, 30]);
}
