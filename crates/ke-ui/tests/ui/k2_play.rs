//! What is on the display while the player walks around, fights and talks in K2, where that isn't what K1 shows.

use std::mem;
use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    ActionView, BarkView, ClassView, Command, ComputerView, ConversationView, EndingView, Gains, InterfaceView,
    ItemView, Lesson, MenuView, Notice, ObjectId, PersonView, PlayerAction, ProgramCommand, ReplyView, SummaryView,
    WayOutView, Words,
};
use ke_ui::Role;
use ke_ui::play::Playing;

use crate::play::{self, FRIEND, LEADER, SECOND, THIRD, field};
use crate::player::Player;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const SPACE: u8 = 0x39;

/// What the party has: a syringe, a tool for droids, and medicine for everybody.
const SYRINGE: ObjectId = ObjectId::new(51);
const TOOL: ObjectId = ObjectId::new(60);
const FOR_ALL: ObjectId = ObjectId::new(61);

fn action(action: PlayerAction, name: u32, icon: &str) -> ActionView {
    ActionView {
        action,
        name: Words::Number(name),
        icon: ResRef::new(icon).expect("a name"),
        count: 1,
        hindrance: None,
    }
}

/// The fight of the other tests in K2: the third of the party is a droid.
fn fight() -> InterfaceView {
    let mut game = play::fight();
    for (member, portrait) in game.party.iter_mut().zip(["po_pmhh01", "po_patton", "po_pt3m4"]) {
        member.portrait = ResRef::new(portrait).expect("a name");
    }
    // Feats have other pictures.
    let icon = |name| ResRef::new(name).expect("a name");
    let target = game.playing.target.as_mut().expect("a target");
    (target.actions[0][0].icon, target.actions[0][1].icon) = (icon("if_crtstrk01"), icon("if_flurry01"));
    game.playing.fight.as_mut().expect("a fight").queue[1] = icon("if_crtstrk01");
    let actions = &mut game.playing.actions;
    actions[1]
        .extend([action(PlayerAction::Item(TOOL), 7, "ip_heal"), action(PlayerAction::Item(FOR_ALL), 8, "ip_heal")]);
    let styles = [(9, "ib_aggressive"), (11, "ib_ranged"), (12, "ib_stationary"), (13, "ib_jedisupport")];
    actions[4] = styles.map(|(style, icon)| action(PlayerAction::Style(style), 123_703, icon)).to_vec();
    actions[5] = [(258, "ifrm_saber01"), (260, "ifrm_saber03")]
        .map(|(form, icon)| action(PlayerAction::Power(form), 111_612, icon))
        .to_vec();
    game.playing.switched_on = vec![PlayerAction::Style(11), PlayerAction::Power(258)];
    game.map.as_mut().expect("a map").picture = Some("lbl_map201tel".into());
    let item = |object, base| ItemView { object, base, ..ItemView::default() };
    let person = |object, is_droid| PersonView {
        object,
        is_droid,
        classes: vec![ClassView { class: 3, level: 4 }, ClassView { class: 11, level: 1 }],
        experience: 11_000,
        next_level: Some(15_000),
        ..PersonView::default()
    };
    // Rows of `baseitems.2da`. Those for everybody aren't in the game any more, so a shield stands for them.
    let items = vec![item(SYRINGE, 55), item(TOOL, 56), item(FOR_ALL, 46)];
    let people = vec![person(LEADER, false), person(SECOND, false), person(THIRD, true)];
    game.menu = Arc::new(MenuView { items, people, ..MenuView::default() });
    game
}

/// Somebody in the middle of [`fight`], who has had every lesson.
fn fighter() -> Player {
    let mut game = fight();
    game.playing.lessons = u128::MAX;
    show(game, SIZE)
}

fn show(game: InterfaceView, size: [u32; 2]) -> Player {
    Player::with(Shipped::k2(), Playing::default(), size, game, field())
}

fn orders(player: &mut Player) -> Vec<Command> {
    mem::take(&mut player.output.commands)
}

fn act(action: PlayerAction, target: ObjectId) -> Command {
    Command::Act { action, target }
}

const LINE: &str =
    "The words of somebody who has a lot to say about everything, and who doesn't stop before all of it is said.";

fn talk() -> ConversationView {
    ConversationView {
        line: LINE.into(),
        is_voiced: true,
        is_spoken: true,
        can_skip: true,
        ..ConversationView::default()
    }
}

/// The player has to answer.
fn question() -> ConversationView {
    let reply = |number| ReplyView {
        number,
        text: format!("Reply {number}, which is long enough to need a second line on a display that isn't very wide."),
        is_open: number != 1,
    };
    ConversationView { is_spoken: false, can_skip: false, replies: (0..3).map(reply).collect(), ..talk() }
}

fn computer(shows_camera: bool) -> Option<ComputerView> {
    Some(ComputerView { look: 0, shows_camera, computer_skill: 7, repair_skill: 3, spikes: 12, parts: 5 })
}

/// Everything that can be on the display, with a name for its picture.
pub fn every_display(size: [u32; 2]) -> Vec<(&'static str, Player)> {
    let quiet = || {
        let mut game = fight();
        (game.playing.fight, game.playing.target) = (None, None);
        game
    };
    let talks = |talk| InterfaceView { conversation: Some(talk), ..fight() };
    let mut calls = quiet();
    calls.bark = Some(BarkView { speaker: FRIEND, text: LINE.into(), place: None });
    calls.playing.way_out = Some(WayOutView { name: Words::Own("Planet - Place".into()), is_open: true });
    let mut defeat = quiet();
    defeat.ending = Some(EndingView { is_defeat: true, speed: 0.0, is_over: false });
    let games = [
        ("fight", fight()),
        ("quiet", quiet()),
        ("calls", calls),
        ("line", talks(talk())),
        ("replies", talks(question())),
        ("computer", talks(ConversationView { computer: computer(false), ..question() })),
        ("camera", talks(ConversationView { computer: computer(true), ..question() })),
        ("defeat", defeat),
    ];
    let mut displays: Vec<_> = games.into_iter().map(|(name, game)| (name, show(game, size))).collect();
    for (_, player) in &mut displays {
        player.wait(0.5);
        player.wait(0.5);
    }
    let mut paused = show(fight(), size);
    paused.key(SPACE);
    paused.wait(0.0);
    let mut medicine = show(fight(), size);
    medicine.press("LBL_ACTION1");
    medicine.point_at("BTN_CHAR3");
    let mut gains = show(quiet(), size);
    tell(&mut gains, everything());
    displays.extend([("paused", paused), ("medicine", medicine), ("gains", gains)]);
    displays
}

/// The game has another summary.
fn tell(player: &mut Player, gains: Gains) {
    player.game.summary = SummaryView { number: player.game.summary.number + 1, gains };
    player.wait(0.0);
}

fn everything() -> Gains {
    Gains {
        credits: 100,
        experience: 50,
        light: 3,
        received: ["A belt with a hook", "Something in a syringe"].map(|name| Words::Own(name.into())).to_vec(),
        influence_gained: vec![0, 8],
        more_force: true,
        ..Gains::default()
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn everything_on_the_display_exists_has_a_name_and_lies_on_it() {
    for size in [[800, 600], [1024, 768], [1280, 1024], [1366, 768], [1920, 1080], [3440, 1440], [720, 1280]] {
        for (name, player) in every_display(size) {
            // What the layout has in the place of faces and bars.
            player.finds_everything_but(&["po_pcarth", "yellowfill"]);
            for node in player.nodes().into_iter().filter(|node| node.role != Role::Row) {
                assert!(node.role == Role::List || !node.name.is_empty(), "{name}: {node:?}");
                let is_inside = node.place.min.x >= 0.0
                    && node.place.min.y >= 0.0
                    && node.place.max.x <= size[0] as f32 + 0.01
                    && node.place.max.y <= size[1] as f32 + 0.01;
                // The bars beside the portraits reach a few units over the edge.
                let is_beyond = ["LBL_MAPBORDER", "PB_FORCE1", "PB_FORCE2", "PB_FORCE3"].contains(&&*node.tag);
                assert!(is_inside || is_beyond, "{name} at {size:?}: {node:?}");
            }
        }
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_leader_has_six_slots_and_the_last_two_show_what_is_on() {
    let mut player = fighter();
    let shown = |player: &mut Player, slot: usize| {
        player.point_at(&format!("LBL_ACTION{slot}"));
        player.click();
        orders(player)
    };
    assert_eq!(shown(&mut player, 4), [act(PlayerAction::Style(11), LEADER)]);
    let text = player.string(123_710);
    assert_eq!(player.text("NOTE").replace('\n', " "), text.replace('\n', " "));
    player.wait(4.1);
    assert_eq!(player.find("NOTE"), None);
    // Whoever only looks at another one doesn't change anything.
    player.press("BTN_ACTIONDOWN5");
    player.point_at("LBL_ACTION5");
    player.point_at("LBL_ACTION0");
    player.wait(0.0);
    assert_eq!(shown(&mut player, 5), [act(PlayerAction::Power(258), LEADER)]);
    player.press("BTN_ACTIONDOWN5");
    assert_eq!(shown(&mut player, 5), [act(PlayerAction::Power(260), LEADER)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_player_says_who_gets_medicine() {
    let mut player = fighter();
    let [ask, on, not_on, cancel] = [124_446, 124_447, 124_448, 124_449].map(|text| player.string(text));
    player.press("LBL_ACTION1");
    assert_eq!((orders(&mut player), player.text("NOTE")), (vec![], format!("{ask}\n{cancel}")));
    player.point_at("BTN_CHAR2");
    assert_eq!(player.text("NOTE"), format!("{on} Second\n{cancel}"));
    player.point_at("BTN_CHAR3");
    assert_eq!(player.text("NOTE"), format!("{not_on} Third\n{cancel}"));
    player.press("BTN_CHAR2");
    assert_eq!(orders(&mut player), [act(PlayerAction::Item(SYRINGE), SECOND)]);
    assert_eq!(player.find("NOTE"), None);
    player.press("BTN_CHAR2");
    assert_eq!(orders(&mut player), [Command::Lead { member: SECOND }], "a portrait does the usual again");

    // Tools are for droids. A click on the box forgets everything.
    player.press("BTN_ACTIONDOWN1");
    player.press("LBL_ACTION1");
    player.press("BTN_CHAR3");
    assert_eq!(orders(&mut player), [act(PlayerAction::Item(TOOL), THIRD)]);
    player.press("LBL_ACTION1");
    player.press("NOTE");
    player.press("BTN_CHAR3");
    assert_eq!(orders(&mut player), [Command::Lead { member: THIRD }]);

    // What can only be for the leader needs no question, and neither does a party of one.
    player.press("BTN_ACTIONDOWN1");
    player.press("LBL_ACTION1");
    assert_eq!(orders(&mut player), [act(PlayerAction::Item(FOR_ALL), LEADER)]);
    player.press("BTN_ACTIONDOWN1");
    player.game.party.truncate(1);
    player.press("LBL_ACTION1");
    assert_eq!(orders(&mut player), [act(PlayerAction::Item(SYRINGE), LEADER)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_button_takes_the_other_weapons_once_in_a_second() {
    let mut player = fighter();
    let switch = [act(PlayerAction::SwitchWeapons, LEADER)];
    player.press("BTN_SWAPWEAPONS");
    player.press("BTN_SWAPWEAPONS");
    assert_eq!(orders(&mut player), switch);
    player.wait(1.1);
    player.press("BTN_SWAPWEAPONS");
    assert_eq!(orders(&mut player), switch);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn lessons_of_k2_come_up() {
    let mut player = fighter();
    player.game.playing.lessons = 0;
    player.notices.push(Notice::Lesson(Lesson(41)));
    player.wait(0.0);
    let [first, second] = [47886, 47887].map(|text| player.string(text));
    let words = |text: &str| text.split_whitespace().take(3).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(words(&player.text("LB_MESSAGE")), words(&first));
    player.press("BTN_OK");
    assert_eq!(words(&player.text("LB_MESSAGE")), words(&second));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_summary_names_items_and_companions() {
    let mut player = fighter();
    tell(&mut player, everything());
    let [received, influence, force] = [42442, 48607, 48610].map(|text| player.string(text));
    let received = received.replace("<CUSTOM0>", "A belt with a hook\nSomething in a syringe");
    assert_eq!(player.text("LBL_RECEIVED_DESC"), received);
    let names = [48391, 22095].map(|name| player.string(name)).join(", ");
    assert_eq!(player.text("LBL_INFLUENCE_RECV_DESC"), influence.replace("<CUSTOM0>", &names));
    assert_eq!(player.text("LBL_MAX_FP_GAINED_DESC"), force);
    assert_eq!((player.find("LBL_LOST"), player.find("LBL_INFLUENCE_LOST_DESC")), (None, None));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_portrait_explains_itself_in_numbers() {
    let mut player = fighter();
    let [health, force, level, missing] = [1061, 1060, 32154, 109_865].map(|text| player.string(text));
    let help = player.find("BTN_CHAR1").expect("the leader").help.expect("an explanation");
    let expected = format!("Leader\n{health}: 30/40\n{force}: 12/60\n{level}: 5\n{missing}: 4000");
    assert_eq!(help, expected);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn after_a_defeat_the_player_chooses_how_to_go_on() {
    let mut game = fight();
    game.ending = Some(EndingView { is_defeat: true, speed: 0.0, is_over: false });
    let mut player = show(game, SIZE);
    assert_eq!(player.screen(), "gameover");
    player.press("BTN_LASTSAVE");
    assert_eq!(player.commands(), [], "nobody presses one by chance");
    player.wait(0.6);
    player.press("BTN_LASTSAVE");
    assert_eq!(player.commands(), [ProgramCommand::Load { folder: "000003 - Second".into() }]);
    player.press("BTN_LOADGAME");
    assert_eq!(player.screen(), "saveload");
    player.key(0x01);
    player.press("BTN_QUIT");
    assert_eq!(player.commands(), [ProgramCommand::ToMainMenu]);
    player.view.saves.clear();
    player.press("BTN_LASTSAVE");
    let text = player.string(42491);
    assert_eq!(player.text("LB_MESSAGE"), text);
}
