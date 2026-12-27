//! Making a character and leading one to a new level, with the game behind the pages.

use std::env;
use std::sync::Arc;

use ke_formats::Install;
use ke_formats::gff::Gender;
use ke_formats::objects::Portrait;
use ke_frame::{Command, DrawItem, InterfaceView, ProgramCommand, Progress, Rect, Step, StepInput, StepView, Way};
use ke_game::object::Object;
use ke_game::{Content, Output, World, step, view};
use ke_math::Vec2;
use ke_rules::{Ability, ClassId, FeatId, Skill};
use ke_ui::creation::ClassSelection;
use ke_ui::front::MainMenu;
use ke_ui::menu::Character;

use crate::player::Player;
use crate::shipped::Shipped;

/// A player whose screens show a game that goes on behind them.
pub struct Making {
    pub player: Player,
    world: World,
    content: Content,
    output: Output,
}

impl Making {
    /// Before the choice between the six figures.
    pub fn at_the_figures(size: [u32; 2]) -> Self {
        Self::of("KOTOR_INSTALL", Shipped::k1(), size)
    }

    fn of(variable: &str, shipped: Shipped, size: [u32; 2]) -> Self {
        let folder = env::var_os(variable).unwrap_or_else(|| panic!("{variable} names the folder of the game"));
        let install = Install::open(folder).expect("a whole install");
        let texts = Arc::new(install.talk_table().expect("a whole table of texts"));
        let content = Content::read(install.game(), texts, install.resources()).expect("readable files");
        let mut player = Player::of(shipped, MainMenu::default(), size);
        player.game.playing.lessons = u128::MAX;
        let mut making = Self { player, world: World::new(1), content, output: Output::default() };
        making.press("BTN_NEWGAME");
        making
    }

    /// The same in K2.
    pub fn in_k2(size: [u32; 2]) -> Self {
        Self::of("KOTOR2_INSTALL", Shipped::k2(), size)
    }

    /// On the sheet of a character who has a new level coming. With `class` as the only class and `level` as the one before.
    pub fn before_a_level(mut self, class: ClassId, level: u8) -> Self {
        for button in ["BTN_SEL3", "QUICK_CHAR_BTN", "BTN_STEPNAME1", "BTN_ACCEPT", "BTN_STEPNAME2", "END_BTN"] {
            self.press(button);
        }
        self.press("BTN_STEPNAME3");
        self.world.destination = None;
        let object = self.world.objects.get_mut(self.world.party.player).expect("the character is there");
        let creature = object.creature_mut().expect("a creature");
        creature.sheet.experience = u32::from(level) * u32::from(level + 1) * 500;
        (creature.sheet.classes[0].class, creature.sheet.classes[0].level) = (class, level);
        self.player.interface.close_all();
        self.player.interface.open(Character::default());
        self.look();
        self
    }

    /// On the main page with the first step of a character that the player makes.
    pub fn by_hand(figure: usize, size: [u32; 2]) -> Self {
        let mut making = Self::at_the_figures(size);
        making.press(&format!("BTN_SEL{figure}"));
        making.press("CUST_CHAR_BTN");
        making
    }

    /// Lets the game and the program do what the screens want, until they want nothing more.
    pub fn settle(&mut self) {
        loop {
            let mut commands = self.player.orders();
            for wanted in self.player.commands() {
                self.player.interface.close_all();
                match wanted {
                    ProgramCommand::NewGame => {
                        self.world = World::new(7);
                        commands.push(Command::NewCharacter);
                        self.player.interface.open(ClassSelection::default());
                    }
                    ProgramCommand::ToMainMenu => {
                        self.player.game = InterfaceView::default();
                        self.player.interface.open(MainMenu::default());
                    }
                    other => panic!("nobody has asked for {other:?}"),
                }
                self.player.wait(0.0);
            }
            if commands.is_empty() {
                break;
            }
            let input = StepInput { commands, ..StepInput::default() };
            step(&mut self.world, &self.content, &input, &mut self.output);
            let lessons = self.player.game.playing.lessons;
            self.player.game = view(&self.world, &self.content, &self.output);
            self.player.game.playing.lessons |= lessons;
            self.player.wait(0.0);
        }
    }

    /// Shows the game as it is now.
    fn look(&mut self) {
        self.player.game = view(&self.world, &self.content, &self.output);
        self.player.game.playing.lessons = u128::MAX;
        self.player.wait(0.0);
        self.settle();
    }

    pub fn press(&mut self, tag: &str) {
        self.player.press(tag);
        self.settle();
    }

    pub fn key(&mut self, key: u8) {
        self.player.key(key);
        self.settle();
    }

    fn screen(&self) -> String {
        self.player.screen()
    }

    fn text(&self, tag: &str) -> String {
        self.player.text(tag)
    }

    #[track_caller]
    fn number(&self, tag: &str) -> i32 {
        self.text(tag).parse().unwrap_or_else(|_| panic!("{tag} says {:?} on {}", self.text(tag), self.screen()))
    }

    /// What the game thinks of the character.
    fn draft(&self) -> &ke_frame::DraftView {
        let creation = self.player.game.creation.as_ref().expect("the pages are open");
        creation.draft.as_ref().expect("the player works on somebody")
    }

    /// The character with which the game begins.
    fn born(&self) -> &Object {
        assert!(self.player.game.creation.is_none(), "the pages are done");
        let way = self.world.destination.as_ref().expect("the game begins");
        assert_eq!(way.module.as_str(), "end_m01aa");
        self.world.objects.get(self.world.party.player).expect("the player's character")
    }

    /// Takes the choice of a face, another one than the figure has.
    fn choose_another_face(&mut self) {
        self.press("BTN_STEPNAME1");
        assert_eq!(self.screen(), "portcust");
        let before = self.draft().portrait;
        for _ in 0..3 {
            self.press("BTN_ARRR");
        }
        self.press("BTN_ARRL");
        self.press("BTN_ACCEPT");
        assert_eq!(self.screen(), "maincg");
        assert_ne!(self.draft().portrait, before);
    }

    /// Gives the character this name.
    fn call(&mut self, name: &str) {
        assert_eq!(self.screen(), "name");
        let proposed = self.text("NAME_BOX_EDIT");
        assert!(proposed.trim_end_matches('_').contains(' '), "a first and a last name: {proposed}");
        self.press("BTN_RANDOM");
        assert_ne!(self.text("NAME_BOX_EDIT"), proposed);
        for _ in 0..30 {
            self.key(BACKSPACE);
        }
        self.player.write(name);
        self.press("END_BTN");
        assert_eq!(self.screen(), "maincg");
        assert_eq!(self.text("LBL_NAME"), name);
    }
}

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const BACKSPACE: u8 = 0x0E;
const ENTER: u8 = 0x1C;
const UP: u8 = 0xC8;
const LEFT: u8 = 0xCB;
const RIGHT: u8 = 0xCD;
const DOWN: u8 = 0xD0;

/// The class and sex of each figure.
const FIGURES: [(ClassId, i32); 6] = [
    (ClassId::SCOUNDREL, 0),
    (ClassId::SCOUT, 0),
    (ClassId::SOLDIER, 0),
    (ClassId::SOLDIER, 1),
    (ClassId::SCOUT, 1),
    (ClassId::SCOUNDREL, 1),
];

/// The tags of the abilities in the order of the rules, and the skills with those of their buttons.
const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
const SKILLS: [(&str, &str); 8] = [
    ("COMPUTER_USE", "COM"),
    ("DEMOLITIONS", "DEM"),
    ("STEALTH", "STE"),
    ("AWARENESS", "AWA"),
    ("PERSUADE", "PER"),
    ("REPAIR", "REP"),
    ("SECURITY", "SEC"),
    ("TREAT_INJURY", "TRE"),
];

impl Making {
    /// Answers the box on top of a page, which has to say this.
    fn read(&mut self, text: u32) {
        assert_eq!(self.screen(), "confirm");
        let expected = self.player.string(text);
        assert_eq!(self.text("LB_MESSAGE"), expected);
        self.press("BTN_OK");
    }

    /// Spends the points on abilities: tries every button first, and then another way than the recommended one.
    fn choose_abilities(&mut self) -> [i32; 6] {
        assert_eq!((self.screen().as_str(), self.number("REMAINING_SELECTIONS_LBL")), ("abchrgen", 30));
        for name in ABILITIES {
            let value = format!("{name}_POINTS_BTN");
            assert!(self.player.find(&format!("{name}_MINUS_BTN")).is_none(), "8 is the least");
            self.press(&format!("{name}_PLUS_BTN"));
            assert_eq!((self.number(&value), self.number("REMAINING_SELECTIONS_LBL")), (9, 29));
            self.press(&format!("{name}_MINUS_BTN"));
            assert_eq!((self.number(&value), self.number("REMAINING_SELECTIONS_LBL")), (8, 30));
        }
        self.press("BTN_ACCEPT");
        self.read(48217);
        self.press("BTN_RECOMMENDED");
        assert_eq!(self.number("REMAINING_SELECTIONS_LBL"), 0);
        // One point goes from the constitution to the charisma, as far as it reaches.
        self.press("CON_MINUS_BTN");
        for name in ["CHA", "INT", "WIS", "STR", "DEX", "CHA"] {
            if self.number("REMAINING_SELECTIONS_LBL") > 0 {
                self.press(&format!("{name}_PLUS_BTN"));
            }
        }
        assert_eq!(self.number("REMAINING_SELECTIONS_LBL"), 0);
        let scores = ABILITIES.map(|name| self.number(&format!("{name}_POINTS_BTN")));
        self.press("BTN_ACCEPT");
        assert_eq!(self.screen(), "maincg");
        assert_eq!(ABILITIES.map(|name| self.number(&format!("{name}_AB_LBL"))), scores);
        scores
    }

    /// Spends points on skills: tries every button first.
    fn choose_skills(&mut self) -> [i32; 8] {
        assert_eq!(self.screen(), "skchrgen");
        let points = self.number("REMAINING_SELECTIONS_LBL");
        for (skill, short) in SKILLS {
            let value = format!("{skill}_POINTS_BTN");
            self.press(&format!("{short}_PLUS_BTN"));
            let cost = self.number("COST_POINTS_LBL");
            assert_eq!((self.number(&value), self.number("REMAINING_SELECTIONS_LBL")), (1, points - cost), "{skill}");
            self.press(&format!("{short}_MINUS_BTN"));
            assert_eq!((self.number(&value), self.number("REMAINING_SELECTIONS_LBL")), (0, points), "{skill}");
        }
        self.press("BTN_RECOMMENDED");
        self.press(if self.player.find("AWA_MINUS_BTN").is_some() { "AWA_MINUS_BTN" } else { "TRE_MINUS_BTN" });
        let ranks = SKILLS.map(|(skill, _)| self.number(&format!("{skill}_POINTS_BTN")));
        assert!(self.number("REMAINING_SELECTIONS_LBL") > 0);
        self.press("BTN_ACCEPT");
        self.read(41815);
        assert_eq!(self.screen(), "maincg");
        ranks
    }

    /// The feats or powers on the page that are this far, by their numbers.
    fn with(&self, progress: Progress) -> Vec<u16> {
        let (StepView::Feats(learning) | StepView::Powers(learning)) = &self.draft().choice else {
            panic!("{:?} is no page to learn on", self.draft().choice);
        };
        let all = learning.chains.iter().flatten();
        all.filter(|it| it.progress == progress).map(|it| it.number).collect()
    }

    /// Chooses a feat or power in the list by a click on its picture.
    fn point_out(&mut self, list: &str, number: u16) {
        let (StepView::Feats(learning) | StepView::Powers(learning)) = &self.draft().choice else { panic!("{list}") };
        let row = learning.chains.iter().flatten().position(|it| it.number == number).expect("it is in the list");
        self.player.press_row(list, row);
        self.settle();
    }

    /// Chooses a feat that the game doesn't recommend.
    fn choose_feat(&mut self) -> u16 {
        assert_eq!(self.screen(), "skillinfo", "the feats that come by themselves");
        assert_eq!(self.player.rows("LB_SKILLS").len(), self.draft().granted.len());
        self.press("BTN_OK");
        assert_eq!((self.screen().as_str(), self.text("STD_REMAINING_SELECTIONS_LBL").as_str()), ("ftchrgen", "1"));
        self.press("BTN_ACCEPT");
        self.read(48215);
        self.press("BTN_RECOMMENDED");
        assert_eq!((self.screen().as_str(), self.player.rows("LB_SKILLS").len()), ("skillinfo", 1));
        self.press("BTN_OK");
        let recommended = self.with(Progress::Chosen);
        assert_eq!(recommended.len(), 1);
        self.point_out("LB_FEATS", recommended[0]);
        self.press("BTN_SELECT");
        assert_eq!(self.with(Progress::Chosen), []);
        let other = self.with(Progress::Available).into_iter().rfind(|feat| *feat != recommended[0]).expect("a feat");
        self.point_out("LB_FEATS", other);
        self.press("BTN_SELECT");
        assert_eq!((self.with(Progress::Chosen), self.text("STD_REMAINING_SELECTIONS_LBL")), (vec![other], "0".into()));
        self.press("BTN_ACCEPT");
        assert_eq!(self.screen(), "maincg");
        other
    }
}

/// From New Game to the first module, with a face, a name and everything else as the game recommends it.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_quick_character_of_every_figure() {
    for (figure, (class, gender)) in (1..).zip(FIGURES) {
        let mut making = Making::at_the_figures(SIZE);
        assert_eq!(making.screen(), "classsel");
        making.press(&format!("BTN_SEL{figure}"));
        assert_eq!(making.screen(), "maincg");
        assert_eq!(making.text("STR_AB_LBL"), "");
        making.press("QUICK_CHAR_BTN");
        let rule = making.content.rules().and_then(|rules| rules.class(class)).expect("a class").clone();
        for (tag, ability) in ["STR", "DEX", "CON", "INT", "WIS", "CHA"].iter().zip(Ability::ALL) {
            let score = making.number(&format!("{tag}_AB_LBL"));
            assert_eq!(score, i32::from(rule.recommended_abilities[ability]), "{tag} of {class:?}");
        }
        making.choose_another_face();
        making.press("BTN_STEPNAME2");
        making.call("Somebody");
        making.press("BTN_STEPNAME3");
        let born = making.born();
        assert_eq!(born.full_name(&making.content, Gender::Male).to_string(), "Somebody");
        let creature = born.creature().expect("a creature");
        assert_eq!((creature.sheet.classes[0].class, creature.sheet.level(), creature.gender), (class, 1, gender));
        assert_eq!(making.screen(), "classsel", "the program closes it");
        making.player.finds_everything_but(&[]);
    }
}

/// The same with every choice made by the player, and each of them changed.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_custom_character_of_every_figure() {
    for (figure, (class, gender)) in (1..).zip(FIGURES) {
        let mut making = Making::by_hand(figure, SIZE);
        making.choose_another_face();
        making.press("BTN_STEPNAME2");
        let scores = making.choose_abilities();
        making.press("BTN_STEPNAME3");
        let ranks = making.choose_skills();
        making.press("BTN_STEPNAME4");
        let feat = making.choose_feat();
        making.press("BTN_STEPNAME5");
        making.call("Some Body");
        let portrait = making.draft().portrait;
        making.press("BTN_STEPNAME6");

        let born = making.born();
        assert_eq!(born.full_name(&making.content, Gender::Male).to_string(), "Some Body");
        let creature = born.creature().expect("a creature");
        let sheet = &creature.sheet;
        assert_eq!((sheet.classes[0].class, sheet.level(), creature.gender), (class, 1, gender));
        assert_eq!(Ability::ALL.map(|ability| i32::from(sheet.abilities[ability])), scores);
        assert_eq!(Skill::ALL.map(|skill| i32::from(sheet.skills.get(skill))), ranks);
        assert!(sheet.skill_points > 0 && sheet.feats.contains(&FeatId(feat)));
        let row = if let Portrait::Row(row) = creature.portrait { row } else { panic!("a row of the table") };
        let faces = making.content.table("portraits").expect("the table");
        let picture = faces.text(row.into(), faces.column("baseresref")).expect("a picture");
        assert!(picture.eq_ignore_ascii_case(portrait.as_str()));
        making.player.finds_everything_but(&[]);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn nothing_is_won_or_lost_on_the_way_back() {
    let mut making = Making::by_hand(3, SIZE);
    making.press("BTN_STEPNAME1");
    making.press("BTN_ACCEPT");
    let start = making.draft().clone();
    for _ in 0..3 {
        making.press("BTN_STEPNAME2");
        making.press("BTN_RECOMMENDED");
        making.press("BTN_ACCEPT");
        making.press("BTN_STEPNAME3");
        assert_eq!(making.number("REMAINING_SELECTIONS_LBL"), 4);
        making.press("BTN_RECOMMENDED");
        making.press("BTN_ACCEPT");
        assert_eq!(making.draft().next, 3);
        making.press("BTN_BACK");
        making.press("BTN_BACK");
        assert_eq!(*making.draft(), start);
        assert_eq!(making.text("STR_AB_LBL"), "");
    }
    // A page that is left without accepting starts anew, too.
    making.press("BTN_STEPNAME2");
    making.press("STR_PLUS_BTN");
    making.press("BTN_BACK");
    assert_eq!(*making.draft(), start);
    making.press("BTN_CANCEL");
    making.read(48541);
    assert_eq!(making.draft().way, Way::Undecided);
    making.key(ESCAPE);
    assert_eq!(making.screen(), "classsel");
    making.key(ESCAPE);
    assert_eq!(making.screen(), "mainmenu");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_steps_leave_the_rest_of_the_page_in_sight() {
    let mut making = Making::by_hand(1, [640, 480]);
    let behind = making.player.picture("lbl_custpnl").expect("the picture behind the steps");
    let items = making.player.drawing().items;
    let seen = items.iter().find_map(|item| match item {
        DrawItem::Quad(quad) if quad.image == Some(behind) => Some(quad.clip),
        _ => None,
    });
    // It is larger than the panel, and black where the name of the class and the saving throws are.
    assert_eq!(seen, Some(Rect::new(Vec2::new(322.0, 87.0), Vec2::new(589.0, 362.0))));
}

/// The whole way without a mouse.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_keys_lead_through_all_pages() {
    let mut making = Making::at_the_figures(SIZE);
    for key in [RIGHT, RIGHT, ENTER, DOWN, ENTER, ENTER] {
        making.key(key);
    }
    assert_eq!((making.screen().as_str(), making.draft().class), ("portcust", 0));
    let before = making.draft().portrait;
    making.key(LEFT);
    making.key(ENTER);
    assert_ne!(making.draft().portrait, before);
    making.key(ENTER);
    assert_eq!(making.screen(), "abchrgen");
    making.key(LEFT);
    making.read(42180);
    for (steps, key) in [(10, RIGHT), (1, DOWN), (10, RIGHT)] {
        for _ in 0..steps {
            making.key(key);
        }
    }
    assert_eq!((making.number("STR_POINTS_BTN"), making.number("DEX_POINTS_BTN")), (18, 17));
    assert_eq!(making.number("REMAINING_SELECTIONS_LBL"), 1, "too few for another one");
    making.key(UP);
    making.key(RIGHT);
    making.read(42181);
    for key in [DOWN, DOWN, RIGHT, ENTER, ENTER] {
        making.key(key);
    }
    assert_eq!((making.screen().as_str(), making.number("REMAINING_SELECTIONS_LBL")), ("skchrgen", 4));
    for _ in 0..3 {
        making.key(DOWN);
    }
    for _ in 0..4 {
        making.key(RIGHT);
    }
    assert_eq!(making.number("AWARENESS_POINTS_BTN"), 4);
    making.key(RIGHT);
    making.read(42464);
    making.key(ENTER);
    making.key(ENTER);
    making.player.wait(0.0);
    assert_eq!(making.screen(), "skillinfo");
    making.key(ENTER);
    assert_eq!(making.screen(), "ftchrgen");
    let known = making.with(Progress::Granted);
    assert!(!known.is_empty());
    while making.with(Progress::Chosen).is_empty() {
        making.key(ENTER);
        if making.screen() == "confirm" {
            making.key(ENTER);
        }
        making.key(RIGHT);
        if making.with(Progress::Chosen).is_empty() {
            making.key(DOWN);
        }
    }
}

/// From the page of the character to a new level and back. A Jedi learns a power with it.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_new_level_has_the_same_pages() {
    for class in [ClassId::SOLDIER, ClassId(3)] {
        let mut making = Making::at_the_figures(SIZE).before_a_level(class, 1);
        let hero = making.world.party.player;
        making.press("BTN_LEVELUP");
        assert_eq!((making.screen().as_str(), making.text("LBL_LEVEL_VAL").as_str()), ("maincg", "2"));
        assert_eq!(making.text("MAIN_TITLE_LBL"), making.player.string(1071));
        making.key(ESCAPE);
        assert_eq!(making.screen(), "maincg", "nobody gets out of a level");
        let mut seen = Vec::new();
        while let Some(draft) = making.player.game.creation.as_ref().and_then(|creation| creation.draft.clone()) {
            let step = draft.steps[draft.next];
            seen.push(step);
            let row = [Step::Abilities, Step::Skills, Step::Feats, Step::Powers, Step::Finish].iter();
            let row = row.clone().position(|other| *other == step).expect("a step of a level") + 1;
            making.press(&format!("BTN_STEPNAME{row}"));
            match step {
                Step::Skills => {
                    making.press("BTN_RECOMMENDED");
                    making.press("BTN_ACCEPT");
                }
                Step::Feats | Step::Powers => {
                    if making.screen() == "skillinfo" {
                        making.press("BTN_OK");
                    }
                    let [recommend, accept] = match step {
                        Step::Feats => ["BTN_RECOMMENDED", "BTN_ACCEPT"],
                        _ => ["RECOMMENDED_BTN", "ACCEPT_BTN"],
                    };
                    making.press(recommend);
                    making.press("BTN_OK");
                    making.press(accept);
                }
                _ => {}
            }
        }
        assert!(seen.starts_with(&[Step::Skills]) && seen.ends_with(&[Step::Finish]), "{seen:?}");
        assert_eq!(seen.contains(&Step::Powers), class == ClassId(3), "{seen:?}");
        let creature = making.world.objects.get(hero).and_then(Object::creature).expect("a creature");
        assert_eq!((creature.sheet.level(), creature.sheet.classes[0].powers.is_empty()), (2, class != ClassId(3)));
        assert_eq!(making.screen(), "character");
        making.player.finds_everything_but(&[]);
    }
}

/// The pages have looks of their own in K2, but the same controls.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_pages_work_in_k2() {
    let mut making = Making::in_k2(SIZE);
    let steps = [
        ("classsel", "BTN_SEL5"),
        ("maincg", "CUST_CHAR_BTN"),
        ("maincg", "BTN_STEPNAME1"),
        ("portcust", "BTN_ARRR"),
        ("portcust", "BTN_ACCEPT"),
        ("maincg", "BTN_STEPNAME2"),
        ("abchrgen", "STR_PLUS_BTN"),
        ("abchrgen", "BTN_RECOMMENDED"),
        ("abchrgen", "BTN_ACCEPT"),
        ("maincg", "BTN_STEPNAME3"),
        ("skchrgen", "COM_PLUS_BTN"),
        ("skchrgen", "BTN_RECOMMENDED"),
        ("skchrgen", "BTN_ACCEPT"),
        ("maincg", "BTN_STEPNAME4"),
        ("skillinfo", "BTN_OK"),
        ("ftchrgen", "BTN_RECOMMENDED"),
        ("skillinfo", "BTN_OK"),
        ("ftchrgen", "BTN_ACCEPT"),
        ("maincg", "BTN_STEPNAME5"),
        ("name", "END_BTN"),
        ("maincg", "BTN_STEPNAME6"),
    ];
    for (screen, button) in steps {
        assert_eq!(making.screen(), screen);
        if screen == "name" {
            let numbers = making.player.picture("uibit_stf_chr4_p").expect("a picture of the main page");
            assert!(making.player.shows(numbers), "the name is a box over the main page");
        }
        making.press(button);
    }
    let way = making.world.destination.as_ref().expect("the game begins");
    assert_eq!(way.module.as_str(), "001ebo");
    // A place in the layout for the portrait.
    making.player.finds_everything_but(&["po_pmha1"]);
}

/// What comes with a level by itself is told at once in K2, unless there is a page for it (0x00903ba0).
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_tells_what_a_level_brings() {
    let told = |making: &mut Making| {
        making.press("BTN_LEVELUP");
        let mut told = Vec::new();
        while making.screen() == "skillinfo" {
            told.push((making.text("LBL_MESSAGE"), making.text("LB_SKILLS")));
            making.press("BTN_OK");
        }
        assert_eq!(making.screen(), "maincg");
        told
    };
    // The second level of a master brings a feat, but none to choose.
    let mut making = Making::in_k2(SIZE).before_a_level(ClassId::JEDI_MASTER, 1);
    let brought = told(&mut making);
    let feat = {
        let feat = making.draft().granted[0];
        making.player.name_of("feat", feat)
    };
    assert_eq!(brought, [(making.player.string(42258), feat)]);
    assert!(!making.draft().steps.contains(&Step::Feats));
    // The eleventh level of a Jedi brings a form. The page for powers tells of it.
    let mut making = Making::in_k2(SIZE).before_a_level(ClassId::JEDI_GUARDIAN, 10);
    assert_eq!(told(&mut making), []);
    assert_eq!(making.draft().granted_powers, [258]);
    for buttons in [["BTN_STEPNAME2", "BTN_ACCEPT", "BTN_OK"], ["BTN_STEPNAME3", "BTN_RECOMMENDED", "BTN_OK"]] {
        buttons.iter().for_each(|button| making.press(button));
    }
    making.press("BTN_ACCEPT");
    making.press("BTN_STEPNAME4");
    let form = making.player.name_of("spells", 258);
    assert_eq!(making.screen(), "skillinfo");
    assert_eq!((making.text("LBL_MESSAGE"), making.text("LB_SKILLS")), (making.player.string(111635), form));
}
