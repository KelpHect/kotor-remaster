//! What the player does while walking around, fighting and talking, and what comes of it.

use std::mem;
use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    ActionView, Alert, BarkView, ChoiceOfParty, Command, ComputerView, ContainerView, ConversationView, CreditsView,
    DrawItem, EndingView, FadeView, FightNews, FightView, Gains, Hindrance, InterfaceView, Lesson, MapView, MemberMark,
    MemberView, MenuView, MinigameKind, MinigameRider, MinigameView, NearbyKind, NearbyView, Notice, ObjectId, Place,
    PlayerAction, PlayingView, ProgramCommand, ReplyView, RisingText, SummaryView, TargetView, VisitView, WayOutView,
    Words,
};
use ke_math::{Vec2, Vec3};
use ke_ui::play::Playing;
use ke_ui::{Cursor, Hum, Input, PadButton, Role, Sound};

use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

pub const LEADER: ObjectId = ObjectId::new(1);
pub const SECOND: ObjectId = ObjectId::new(2);
pub const THIRD: ObjectId = ObjectId::new(3);
const ENEMY: ObjectId = ObjectId::new(10);
pub const FRIEND: ObjectId = ObjectId::new(11);
const CRATE: ObjectId = ObjectId::new(12);

fn action(action: PlayerAction, name: u32, icon: &str, count: u32) -> ActionView {
    ActionView { action, name: Words::Number(name), icon: ResRef::new(icon).expect("a name"), count, hindrance: None }
}

fn member(object: ObjectId, name: &str, portrait: &str, mark: MemberMark) -> MemberView {
    MemberView {
        object,
        name: Words::Own(name.into()),
        portrait: ResRef::new(portrait).expect("a name"),
        hit_points: 30,
        max_hit_points: 40,
        force_points: 12,
        max_force_points: 60,
        mark,
        ..MemberView::default()
    }
}

fn nearby(object: ObjectId, kind: NearbyKind, is_hostile: bool, distance: f32) -> NearbyView {
    NearbyView { object, kind, is_hostile, distance, height: 1.75 }
}

/// Three of a party in a fight, with something in every slot.
pub fn fight() -> InterfaceView {
    let strike = action(PlayerAction::Feat(8), 5, "i_crtstrk01", 1);
    let flurry = action(PlayerAction::Feat(11), 6, "i_flurry01", 1);
    let push = action(PlayerAction::Power(23), 7, "ip_push", 1);
    let grenade = action(PlayerAction::Item(ObjectId::new(50)), 8, "ip_stun", 3);
    let valor = action(PlayerAction::Power(22), 9, "ip_mind", 1);
    let heal = action(PlayerAction::Power(28), 10, "ip_heal", 1);
    let kit = action(PlayerAction::Item(ObjectId::new(51)), 11, "ip_heal", 12);
    let mine = action(PlayerAction::Item(ObjectId::new(52)), 12, "ip_stun", 2);
    InterfaceView {
        party: vec![
            member(LEADER, "Leader", "po_pfhc1", MemberMark::Effects { helping: 3, hindering: 2 }),
            member(SECOND, "Second", "po_pbastila", MemberMark::LevelUp),
            member(THIRD, "Third", "po_pcarth", MemberMark::Debilitated),
        ],
        playing: PlayingView {
            actions: [vec![valor, heal], vec![kit], Vec::new(), vec![mine], Vec::new(), Vec::new()],
            nearby: vec![
                nearby(ENEMY, NearbyKind::Creature, true, 6.0),
                nearby(FRIEND, NearbyKind::Creature, false, 9.0),
                nearby(CRATE, NearbyKind::Container, false, 4.0),
            ],
            target: Some(TargetView {
                object: ENEMY,
                name: Words::Own("Somebody".into()),
                hit_points: 12,
                max_hit_points: 20,
                is_poisoned: false,
                actions: [vec![strike, flurry], vec![push], vec![grenade]],
                usual: Some(PlayerAction::Attack),
            }),
            fight: Some(FightView {
                queue: ["i_attack", "i_crtstrk01", "ip_push"].map(|name| ResRef::new(name).expect("a name")).to_vec(),
                is_acting: false,
                news: FightNews::Engaged,
            }),
            is_solo: Some(false),
            is_hiding: Some(false),
            ..PlayingView::default()
        },
        map: Some(MapView {
            picture: Some("lbl_mapm01aa".into()),
            cells: [44, 32],
            seen: (0..45 * 33).map(|cell| (cell % 45) > 14).collect(),
            members: vec![Some([120, 90])],
            ..MapView::default()
        }),
        ..InterfaceView::default()
    }
}

/// Where everybody of [`fight`] stands.
pub fn field() -> Scenery {
    Scenery::new([
        (LEADER, Vec3::new(0.0, 2.0, 0.0)),
        (ENEMY, Vec3::new(0.6, 6.0, 0.0)),
        (FRIEND, Vec3::new(-3.0, 9.0, 0.0)),
        (CRATE, Vec3::new(3.0, 4.0, 0.0)),
    ])
}

const SIZE: [u32; 2] = [1024, 768];

const SIZES: [[u32; 2]; 8] =
    [[640, 480], [800, 600], [1280, 1024], [1366, 768], [1920, 1080], [3440, 1440], [3840, 2160], [720, 1280]];

const LINE: &str =
    "The words of somebody who has a lot to say about everything, and who doesn't stop before all of it is said.";

/// Somebody says something.
fn talk() -> ConversationView {
    ConversationView {
        line: LINE.into(),
        is_voiced: true,
        is_spoken: true,
        can_skip: true,
        ..ConversationView::default()
    }
}

/// The player has to answer, but not with the second of the replies.
fn question(replies: usize) -> ConversationView {
    let reply = |number: usize| ReplyView {
        number: number as u32,
        text: format!(
            "Reply {number}, which is long enough to need a second line on a display that isn't very wide at all."
        ),
        is_open: number != 1,
    };
    ConversationView { is_spoken: false, can_skip: false, replies: (0..replies).map(reply).collect(), ..talk() }
}

fn computer(shows_camera: bool) -> Option<ComputerView> {
    Some(ComputerView { look: 0, shows_camera, computer_skill: 7, repair_skill: 3, spikes: 12, parts: 5 })
}

/// The party of [`fight`] talks, once the bands have come in.
fn talker(talk: ConversationView, size: [u32; 2]) -> Player {
    let game = InterfaceView { conversation: Some(talk), ..fight() };
    let mut player = Player::with(Shipped::k1(), Playing::default(), size, game, field());
    player.wait(0.5);
    player.wait(0.0);
    player
}

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const ENTER: u8 = 0x1C;
const UP: u8 = 0xC8;
const TAB: u8 = 0x0F;
const LEFT_SHIFT: u8 = 0x2A;
const SPACE: u8 = 0x39;

/// Somebody in the middle of [`fight`], who has had every lesson.
fn fighter() -> Player {
    let mut game = fight();
    game.playing.lessons = u128::MAX;
    Player::with(Shipped::k1(), Playing::default(), SIZE, game, field())
}

/// What the game was told since the last time.
fn orders(player: &mut Player) -> Vec<Command> {
    mem::take(&mut player.output.commands)
}

/// Where on the display somebody's head is.
fn head(player: &Player, object: ObjectId) -> Vec2 {
    let place = player.scenery.places[&object] + Vec3::Z * 1.7;
    let [width, height] = player.size.map(|side| side as f32);
    Vec2::new(width / 2.0 + place.x / place.y * height * 0.75, height / 2.0 - (place.z - 1.7) / place.y * height * 0.75)
}

fn point_at(player: &mut Player, place: Vec2) {
    player.act(&[Input::PointerMoved(place)]);
}

fn act(action: PlayerAction, target: ObjectId) -> Command {
    Command::Act { action, target }
}

/// Everything that can be on the display of K1.
pub fn every_display() -> Vec<Player> {
    let mut calls =
        InterfaceView { bark: Some(BarkView { speaker: FRIEND, text: LINE.into(), place: None }), ..fight() };
    calls.playing.way_out = Some(WayOutView { name: Words::Own("Planet - Place".into()), is_open: true });
    let mut displays: Vec<Player> = [fight(), calls]
        .into_iter()
        .map(|game| Player::with(Shipped::k1(), Playing::default(), SIZE, game, field()))
        .collect();
    displays.iter_mut().for_each(|player| player.wait(1.0));
    let mut paused = fighter();
    paused.key(SPACE);
    paused.wait(0.0);
    let talks = [
        talk(),
        question(12),
        ConversationView { computer: computer(false), ..question(3) },
        ConversationView { computer: computer(true), ..question(1) },
    ];
    displays.push(paused);
    displays.extend(talks.map(|talk| talker(talk, SIZE)));
    displays
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everything_on_the_display_exists_has_a_name_and_lies_on_it() {
    let quiet = InterfaceView {
        bark: Some(BarkView { speaker: FRIEND, text: LINE.into(), place: None }),
        playing: PlayingView {
            way_out: Some(WayOutView { name: Words::Own("Planet - Place".into()), is_open: true }),
            fight: None,
            target: None,
            ..fight().playing
        },
        ..fight()
    };
    let talks = |talk| InterfaceView { conversation: Some(talk), ..fight() };
    let games = [
        fight(),
        quiet,
        talks(talk()),
        talks(question(12)),
        talks(ConversationView { computer: computer(false), ..question(3) }),
        talks(ConversationView { computer: computer(true), ..question(1) }),
    ];
    for (size, game) in SIZES.into_iter().flat_map(|size| games.iter().map(move |game| (size, game))) {
        let mut player = Player::with(Shipped::k1(), Playing::default(), size, game.clone(), field());
        player.wait(1.0);
        assert_eq!(player.missing(), [""; 0]);
        for node in player.nodes().into_iter().filter(|node| node.role != Role::Row) {
            assert!(node.role == Role::List || !node.name.is_empty(), "{node:?}");
            let is_inside = node.place.min.x >= 0.0
                && node.place.min.y >= 0.0
                && node.place.max.x <= size[0] as f32 + 0.01
                && node.place.max.y <= size[1] as f32 + 0.01;
            // The frame of the small map goes a few units over the edge.
            assert!(is_inside || node.tag == "LBL_MAPBORDER", "at {size:?}: {node:?}");
        }
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_slot_does_what_it_shows() {
    let mut player = fighter();
    player.press("LBL_ACTION0");
    player.press("LBL_TARGET0");
    let [valor, strike] = [act(PlayerAction::Power(22), LEADER), act(PlayerAction::Feat(8), ENEMY)];
    assert_eq!(orders(&mut player), [valor.clone(), strike]);
    assert!(player.sounds().contains(&Sound::ACTION));

    // The arrows and the wheel lead to the others, and around the end back to the first.
    player.press("BTN_ACTIONDOWN0");
    player.press("LBL_ACTION0");
    player.act(&[Input::Wheel(-1.0)]);
    player.click();
    player.act(&[Input::Wheel(1.0)]);
    player.click();
    let heal = act(PlayerAction::Power(28), LEADER);
    assert_eq!(orders(&mut player), [heal.clone(), valor, heal]);
    // The slot stays with its action when the game gives it more.
    let new = action(PlayerAction::Power(8), 13, "ip_speedburst", 1);
    player.game.playing.actions[0].insert(0, new);
    player.key(0x05);
    assert_eq!(orders(&mut player), [act(PlayerAction::Power(28), LEADER)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_slot_says_why_nothing_comes_of_it() {
    let mut player = fighter();
    player.game.playing.actions[0][0].hindrance = Some(Hindrance::NoForcePoints);
    player.press("LBL_ACTION0");
    assert_eq!(orders(&mut player), []);
    assert!(player.sounds().contains(&Sound::ERROR));
    let reason = player.string(38613);
    assert_eq!(player.text("LBL_ACTIONDESC"), reason);
    // After five seconds it says again what the slot does.
    player.wait(5.1);
    let name = player.string(9);
    assert_eq!(player.text("LBL_ACTIONDESC"), name);

    // Whoever has fallen can't do anything.
    player.game.party[0].mark = MemberMark::Fallen;
    player.press("LBL_TARGET1");
    assert_eq!(orders(&mut player), []);
    let reason = player.string(47936);
    assert_eq!(player.text("LBL_NAME"), reason);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_line_over_the_slots_says_what_the_one_under_the_pointer_does() {
    let mut player = fighter();
    assert_eq!(player.find("LBL_ACTIONDESC"), None);
    player.point_at("LBL_ACTION1");
    let kit = player.string(11);
    assert_eq!(player.text("LBL_ACTIONDESC"), format!("{kit} (12)"));
    player.point_at("BTN_ACTION2");
    assert_eq!(player.find("LBL_ACTIONDESC"), None, "an empty slot");
    player.point_at("LBL_TARGET1");
    let push = player.string(7);
    assert_eq!(player.text("LBL_NAME"), push);
    player.point_at("LBL_ACTION1");
    assert_eq!(player.text("LBL_NAME"), "Somebody");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_block_lies_over_the_target_and_stays_while_the_pointer_is_on_it() {
    let mut player = fighter();
    let block = |player: &Player| {
        let [name, slot] = ["LBL_NAME", "BTN_TARGET1"].map(|tag| player.find(tag).expect("a part").place);
        (((name.min.x + name.max.x) / 2.0).round(), slot.max.y.round())
    };
    // 1.75 metres over the ground, and 32 units over that.
    let over = |x: f32, y: f32| ((512.0 + x / y * 576.0).round(), (384.0 - 0.05 / y * 576.0 - 32.0 + 1.0).round());
    let (x, y) = block(&player);
    let expected = over(0.6, 6.0);
    assert!((x - expected.0).abs() <= 1.0 && (y - expected.1).abs() <= 3.0, "{x} {y} {expected:?}");
    player.point_at("LBL_TARGET1");
    player.scenery.places.insert(ENEMY, Vec3::new(-2.0, 6.0, 0.0));
    player.wait(0.1);
    assert_eq!(block(&player), (x, y));
    player.point_at("LBL_ACTION1");
    player.wait(0.4);
    assert_eq!(block(&player), (x, y), "for another half a second");
    player.wait(0.2);
    player.wait(0.0);
    assert_eq!(block(&player).0, over(-2.0, 6.0).0);

    // A target behind the camera has its block at the side to turn to. The camera sees it on the other one.
    player.scenery.places.insert(ENEMY, Vec3::new(3.0, -6.0, 0.0));
    player.wait(0.1);
    assert!(block(&player).0 > 800.0);
    player.scenery.places.insert(ENEMY, Vec3::new(-3.0, -6.0, 0.0));
    player.wait(0.1);
    assert!(block(&player).0 < 200.0);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_click_in_the_world_takes_a_target_or_does_the_usual_thing_to_it() {
    let mut player = fighter();
    let friend = head(&player, FRIEND);
    point_at(&mut player, friend + Vec2::new(20.0, -10.0));
    assert_eq!(player.output.cursor, Cursor::Select);
    player.click();
    assert_eq!(orders(&mut player), [Command::SetTarget(FRIEND)]);
    // The program knows better what the pointer touches than the marks do.
    player.scenery.pointed = Some(ENEMY);
    point_at(&mut player, friend);
    assert_eq!(player.output.cursor, Cursor::Attack);
    player.click();
    assert_eq!(orders(&mut player), [act(PlayerAction::Attack, ENEMY)]);
    // The name is as good as the target, and an empty place is nothing.
    player.scenery.pointed = None;
    player.press("LBL_NAME");
    assert_eq!(player.output.cursor, Cursor::Attack);
    assert_eq!(orders(&mut player), [act(PlayerAction::Attack, ENEMY)]);
    point_at(&mut player, Vec2::new(300.0, 650.0));
    assert_eq!(player.output.cursor, Cursor::Arrow);
    player.click();
    assert_eq!(orders(&mut player), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_game_pauses_when_the_player_wants_it_to_and_says_why() {
    let mut player = fighter();
    player.key(SPACE);
    assert_eq!((orders(&mut player), player.screen()), (vec![Command::SetPaused(true)], "pause".into()));
    let text = player.string(1508);
    assert_eq!(player.text("LBL_PAUSEREASON"), text);
    // The player goes on giving orders, and a click on the box ends the pause.
    player.press("LBL_ACTION1");
    assert_eq!(orders(&mut player).len(), 1);
    player.press("BTN_UNPAUSE");
    assert_eq!((orders(&mut player), player.screen()), (vec![Command::SetPaused(false)], "mipc2".into()));

    for (alert, text) in [(Alert::MineSighted, 49118), (Alert::MemberFallen, 42397)] {
        player.notices.push(Notice::Alert(alert));
        player.wait(0.0);
        assert_eq!(orders(&mut player), [Command::SetPaused(true)], "{alert:?}");
        let text = player.string(text);
        assert_eq!(player.text("LBL_PAUSEREASON"), text);
        player.press("TB_PAUSE");
        assert_eq!(orders(&mut player), [Command::SetPaused(false)]);
    }
    // The end of a round doesn't, as long as the player hasn't asked for it.
    player.notices.push(Notice::Alert(Alert::RoundOver));
    player.wait(0.0);
    assert_eq!(orders(&mut player), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_game_pauses_later_behind_a_door_and_once_for_several_who_fall() {
    let mut player = fighter();
    player.game.playing.fight = None;
    player.game.playing.nearby[2].kind = NearbyKind::Door;
    let target = player.game.playing.target.as_mut().expect("a target");
    (target.object, target.usual) = (CRATE, Some(PlayerAction::Open));
    player.press("LBL_NAME");
    orders(&mut player);
    player.notices.push(Notice::Alert(Alert::EnemySighted));
    player.wait(0.5);
    player.wait(0.4);
    assert_eq!(orders(&mut player), []);
    player.wait(0.2);
    assert_eq!(orders(&mut player), [Command::SetPaused(true)]);

    let mut player = fighter();
    for (seconds, pauses) in [(0.0, true), (1.0, false), (1.5, true)] {
        player.wait(seconds);
        player.notices.push(Notice::Alert(Alert::MemberFallen));
        player.wait(0.0);
        assert_eq!(player.game.paused, pauses, "after {seconds}");
        player.game.paused = false;
        player.wait(0.0);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_enemy_in_sight_names_the_key_that_goes_on() {
    let mut player = fighter();
    player.notices.push(Notice::Alert(Alert::EnemySighted));
    player.wait(0.0);
    let text = player.text("LBL_PAUSEREASON");
    assert!(!text.contains('<') && text != player.string(48212), "{text}");
    assert_eq!(player.find("LBL_PRESS"), None);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_wants_to_hide_leaves_the_others_behind() {
    let mut player = fighter();
    player.press("TB_STEALTH");
    let text = player.string(37890);
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), text));
    assert_eq!(orders(&mut player), [Command::SetPaused(true)]);
    player.press("BTN_OK");
    let [solo, goes_on] = [Command::SetSolo { solo: true }, Command::SetPaused(false)];
    assert_eq!(orders(&mut player), [solo, Command::SetHiding(true), goes_on]);

    // Alone nobody asks.
    (player.game.playing.is_solo, player.game.playing.is_hiding) = (Some(true), Some(true));
    player.press("TB_STEALTH");
    assert_eq!(orders(&mut player), [Command::SetHiding(false)]);
    player.press("TB_SOLO");
    let text = player.string(37892);
    assert_eq!(player.text("LB_MESSAGE"), text);
    player.press("BTN_CANCEL");
    assert_eq!(orders(&mut player), [Command::SetPaused(true), Command::SetPaused(false)]);

    player.game.playing.is_hiding = None;
    player.game.playing.is_solo = None;
    player.wait(0.0);
    assert_eq!((player.find("TB_STEALTH"), player.find("TB_SOLO")), (None, None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_portrait_leads_to_its_member() {
    let mut player = fighter();
    player.press("BTN_CHAR2");
    assert_eq!(orders(&mut player), [Command::Lead { member: SECOND }]);
    // Of two the second one has the place next to the leader, which is the third one's otherwise.
    player.game.party.remove(1);
    player.wait(0.0);
    assert_eq!(player.find("BTN_CHAR2"), None);
    player.press("BTN_CHAR3");
    assert_eq!(orders(&mut player), [Command::Lead { member: THIRD }]);
    player.game.party[1].mark = MemberMark::Fallen;
    player.press("BTN_CHAR3");
    assert_eq!(orders(&mut player), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_buttons_keys_and_portraits_open_the_menu() {
    type Way = fn(&mut Player);
    let ways: [(&str, Way); 6] = [
        ("inventory", |player| player.press("BTN_INV")),
        ("map", |player| player.press("BTN_MINIMAP")),
        ("optionsingame", |player| player.key(ESCAPE)),
        ("messages", |player| player.key(0x24)),
        ("equip", |player| player.press("BTN_CHAR1")),
        ("character", |player| {
            player.game.party[0].mark = MemberMark::LevelUp;
            player.press("BTN_CHAR1");
        }),
    ];
    for (page, open) in ways {
        let mut player = fighter();
        open(&mut player);
        assert_eq!(player.screen(), page);
        assert!(orders(&mut player).contains(&Command::SetPaused(true)), "{page}");
        player.key(ESCAPE);
        assert_eq!((player.screen(), player.game.paused), ("mipc2".into(), false), "{page}");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn places_and_the_choice_of_companions_open_when_the_game_says_so() {
    let mut player = fighter();
    player.game.visit =
        Some(Arc::new(VisitView::Container(ContainerView { object: CRATE, ..ContainerView::default() })));
    player.wait(0.0);
    assert_eq!(player.screen(), "container");
    player.game.visit = None;
    let menu = MenuView { choice: Some(ChoiceOfParty::default()), ..MenuView::default() };
    player.game.menu = Arc::new(menu);
    player.wait(0.0);
    assert_eq!(player.screen(), "partyselection");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_slot_is_lit_wherever_the_pointer_is_on_it() {
    let mut player = fighter();
    let lit = player.picture("lbl_mibox00a");
    let is_lit = |player: &mut Player| {
        let drawn = |item: &DrawItem| matches!(item, DrawItem::Quad(quad) if quad.image == lit);
        player.drawing().items.iter().any(drawn)
    };
    assert!(!is_lit(&mut player));
    for tag in ["LBL_ACTION0", "BTN_ACTIONUP0", "BTN_ACTIONDOWN0"] {
        player.point_at(tag);
        assert!(is_lit(&mut player), "{tag}");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn news_of_a_fight_that_go_away_make_room_for_how_to_end_it() {
    let mut player = fighter();
    let mut say = |news, seconds| {
        player.game.playing.fight.as_mut().expect("a fight").news = news;
        player.wait(seconds);
        player.text("LBL_CMBTMODEMSG")
    };
    let texts = [FightNews::Blocked, FightNews::Closing, FightNews::Engaged, FightNews::Closing];
    let texts = [say(texts[0], 0.1), say(texts[1], 2.0), say(texts[2], 1.0), say(texts[3], 0.1)];
    let [blocked, engaged, closing] = [47859, 48208, 42477].map(|text| player.string(text));
    assert_eq!(texts, [blocked.clone(), blocked, engaged, closing]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_fight_ends_with_its_button() {
    let mut player = fighter();
    player.press("BTN_CLEARONE");
    player.press("BTN_CLEARONE2");
    player.press("BTN_CLEARALL");
    assert_eq!(orders(&mut player), [Command::TakeBackAction, Command::TakeBackAction, Command::Disengage]);
    player.game.playing.fight = None;
    player.wait(0.0);
    assert_eq!((player.find("BTN_CLEARALL"), player.find("LBL_QUEUE0")), (None, None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn keys_do_what_the_table_says() {
    let mut player = fighter();
    let keys = [TAB, 0x10, 0x12, 0x2d];
    for key in keys {
        player.key(key);
    }
    let next = |backwards| Command::NextTarget { backwards };
    let expected = [Command::NextLeader, next(true), Command::SetPaused(true), next(false), Command::Flourish];
    assert_eq!(orders(&mut player), expected);
    // A held key goes on from target to target.
    player.act(&[Input::KeyDown { key: 0x12, is_repeat: true }]);
    assert_eq!(orders(&mut player), [next(false)]);
    // The first slot over the target, then its next action, then that one after everything else is forgotten.
    let slot = 0x02;
    player.key(slot);
    player.act(&[Input::KeyDown { key: LEFT_SHIFT, is_repeat: false }]);
    player.key(slot);
    player.press("LBL_TARGET0");
    player.act(&[Input::KeyUp(LEFT_SHIFT)]);
    let [strike, flurry] = [8, 11].map(|feat| act(PlayerAction::Feat(feat), ENEMY));
    assert_eq!(orders(&mut player), [strike, Command::Disengage, flurry]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_controller_goes_through_the_slots() {
    let mut player = fighter();
    let press = |player: &mut Player, button| player.act(&[Input::PadDown { button, is_repeat: false }]);
    press(&mut player, PadButton::A);
    assert_eq!(orders(&mut player), [act(PlayerAction::Attack, ENEMY)], "without a slot the usual thing");
    for button in [PadButton::Right, PadButton::Down, PadButton::A] {
        press(&mut player, button);
    }
    assert_eq!(orders(&mut player), [act(PlayerAction::Feat(11), ENEMY)]);
    // The empty slot is passed over.
    for button in [PadButton::Left, PadButton::A, PadButton::Left, PadButton::A] {
        press(&mut player, button);
    }
    let [mine, kit] = [(52, LEADER), (51, LEADER)].map(|(id, to)| act(PlayerAction::Item(ObjectId::new(id)), to));
    assert_eq!(orders(&mut player), [act(PlayerAction::Feat(11), ENEMY), act(PlayerAction::Feat(11), ENEMY)]);
    player.wait(0.0);
    for button in
        [PadButton::B, PadButton::Left, PadButton::A, PadButton::Left, PadButton::A, PadButton::B, PadButton::B]
    {
        press(&mut player, button);
    }
    assert_eq!(orders(&mut player), [mine, kit, Command::TakeBackAction]);
    for button in [PadButton::Y, PadButton::X] {
        press(&mut player, button);
    }
    assert_eq!(orders(&mut player), [Command::NextLeader, Command::SetPaused(true)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn what_the_party_got_is_summed_up_once() {
    let mut player = fighter();
    tell(
        &mut player,
        Gains {
            credits: 60,
            credits_both_ways: true,
            experience: 50,
            journal: true,
            quest_done: true,
            light: 2,
            dark: 3,
            ..Gains::default()
        },
    );
    assert_eq!(player.screen(), "statussummary");
    assert!(player.sounds().contains(&Sound::QUEST_DONE));
    let [credits, net, experience] = [42437, 47933, 42438].map(|text| player.string(text));
    assert_eq!(player.text("LBL_CREDITS_DESC"), net + &credits.replace("<CUSTOM0>", "60"));
    assert_eq!(player.text("LBL_XP_DESC"), experience.replace("<CUSTOM0>", "50"));
    assert_eq!((player.find("LBL_LOST"), player.find("LBL_STEALTH_DESC")), (None, None));
    player.wait(0.3);
    let signs = ["LBL_JOURNAL", "LBL_CASH", "LBL_PLOTXP", "LBL_STEALTHXP", "LBL_DARKSHIFT", "LBL_LIGHTSHIFT"];
    player.press("BTN_OK");
    let shown = |player: &Player| signs.map(|sign| player.find(sign).is_some());
    assert_eq!(shown(&player), [true, true, true, false, true, false]);
    player.sounds();
    player.wait(0.3);
    assert_eq!((player.screen(), player.sounds()), ("mipc2".into(), vec![Sound::GAIN]), "once the box has gone");
    player.wait(4.0);
    assert_eq!(shown(&player), [false; 6]);

    // Without the box there are only the signs.
    player.view.settings.feedback.status_summary = false;
    tell(&mut player, Gains { received: vec![Words::default()], ..Gains::default() });
    assert_eq!((player.screen(), player.find("LBL_ITEMRCVD").is_some()), ("mipc2".into(), true));
}

/// The game has another summary.
fn tell(player: &mut Player, gains: Gains) {
    player.game.summary = SummaryView { number: player.game.summary.number + 1, gains };
    player.wait(0.0);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_lesson_comes_once_and_the_game_waits_for_it() {
    let mut player = fighter();
    player.game.playing.lessons = 0;
    player.press("BTN_ACTIONDOWN0");
    assert_eq!(player.screen(), "confirm");
    assert_eq!(orders(&mut player), [Command::EndLesson(Lesson(5)), Command::SetPaused(true)]);
    let text = player.string(48564);
    assert_eq!(player.text("LB_MESSAGE"), text);
    player.press("BTN_OK");
    assert_eq!((player.screen(), orders(&mut player)), ("mipc2".into(), vec![Command::SetPaused(false)]));
    player.game.playing.lessons = 1 << 5;
    player.press("BTN_ACTIONDOWN0");
    assert_eq!(player.screen(), "mipc2");

    // Some have several pages, and whoever doesn't want lessons gets none.
    // Twice at once is once.
    player.notices.extend([Notice::Lesson(Lesson(40)), Notice::Lesson(Lesson(40))]);
    player.wait(0.0);
    for text in [42622, 42623, 42624] {
        let text = player.string(text);
        assert_eq!(player.text("LB_MESSAGE"), text);
        player.press("BTN_OK");
    }
    assert_eq!(player.screen(), "mipc2");
    player.view.settings.feedback.tutorials = false;
    player.notices.push(Notice::Lesson(Lesson(41)));
    player.wait(0.0);
    assert_eq!(player.screen(), "mipc2");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_script_tells_something_while_the_game_waits() {
    let mut player = fighter();
    let icon = ResRef::new("lbl_iquest").expect("a name");
    player.notices.push(Notice::Message { text: Words::Own("Words of a script".into()), icon: Some(icon) });
    player.wait(0.0);
    assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), "Words of a script".into()));
    // The picture moves the text down by its height.
    let box_top = player.find("LB_MESSAGE").expect("a text").place.min.y;
    player.press("BTN_OK");
    assert_eq!(orders(&mut player), [Command::SetPaused(true), Command::SetPaused(false)]);
    player.notices.push(Notice::Message { text: Words::Own("Words of a script".into()), icon: None });
    player.wait(0.0);
    let button = |player: &Player| player.find("BTN_OK").expect("a button").place.min.y;
    let plain = player.find("LB_MESSAGE").expect("a text").place.min.y;
    // The whole box is in the middle: 32 more of height move its upper edge up by half of that.
    assert_eq!((box_top - plain, button(&player) > plain), (16.0, true));
    assert_eq!(player.missing(), [""; 0]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn numbers_rise_from_heads_and_fade() {
    let mut player = fighter();
    let before = player.drawing().items.len();
    for text in [RisingText::Harm(7), RisingText::Miss] {
        player.notices.push(Notice::Rising { object: ENEMY, text });
    }
    player.wait(0.0);
    let after = player.drawing().items.len();
    assert!(after > before, "{before} {after}");
    player.wait(1.6);
    assert_eq!(player.drawing().items.len(), before);
    player.view.settings.feedback.floating_numbers = false;
    player.notices.push(Notice::Rising { object: ENEMY, text: RisingText::Harm(7) });
    player.wait(0.0);
    assert_eq!(player.drawing().items.len(), before);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn words_stand_below_the_picture_and_above_it_when_the_player_answers() {
    let words = |player: &Player| player.find("LBL_MESSAGE").expect("words").place;
    let mut player = talker(talk(), SIZE);
    // The picture is three sevenths of the width tall, and the bands share what is left: 165 of 768.
    assert_eq!(words(&player).min.y, 768.0 - 165.0);
    assert_eq!((player.find("BTN_CHAR1"), player.output.cursor), (None, Cursor::Hidden), "nothing else is there");
    player.game.conversation = Some(question(2));
    player.wait(0.0);
    let lines = words(&player);
    assert_eq!((lines.max.y, player.output.cursor), (165.0 - 5.0, Cursor::Arrow));
    // A long speech on a wide display makes room for itself.
    let long = ConversationView { line: LINE.repeat(8), ..talk() };
    let player = talker(long, [1280, 720]);
    let lines = words(&player);
    assert!(lines.max.y - lines.min.y > 100.0 && lines.max.y <= 720.0, "{lines:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_bands_come_in_before_the_words() {
    let game = InterfaceView { conversation: Some(talk()), ..fight() };
    let mut player = Player::with(Shipped::k1(), Playing::default(), SIZE, game, field());
    player.wait(0.25);
    let bands: Vec<f32> = player
        .drawing()
        .items
        .iter()
        .filter_map(|item| if let DrawItem::Quad(quad) = item { Some(quad) } else { None })
        .filter(|quad| quad.image.is_none())
        .map(|quad| quad.corners[2].y - quad.corners[0].y)
        .collect();
    assert_eq!((bands, player.find("LBL_MESSAGE")), (vec![82.0, 82.0], None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_line_is_skipped_only_when_it_may_be() {
    let mut player = talker(talk(), SIZE);
    point_at(&mut player, Vec2::new(500.0, 300.0));
    player.click();
    player.press("LBL_MESSAGE");
    player.key(ENTER);
    player.act(&[Input::PadDown { button: PadButton::A, is_repeat: false }]);
    assert_eq!(orders(&mut player), vec![Command::SkipLine; 4]);
    player.game.conversation = Some(ConversationView { can_skip: false, ..talk() });
    player.press("LBL_MESSAGE");
    player.key(ENTER);
    assert_eq!(orders(&mut player), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_reply_is_chosen_by_its_number_with_the_pointer_or_with_the_arrows() {
    let mut player = talker(question(12), SIZE);
    let rows = player.rows("LB_REPLIES");
    assert!(rows[0].name.starts_with("1. ") && rows[8].name.starts_with("9. ") && rows[9].name.starts_with("-. "));
    player.key(0x04);
    player.press_row("LB_REPLIES", 11);
    player.key(UP);
    player.key(ENTER);
    let choose = |index| Command::ChooseReply { index };
    assert_eq!(orders(&mut player), [choose(2), choose(11), choose(10)]);
    // The second one is only shown.
    player.key(0x03);
    player.press_row("LB_REPLIES", 1);
    assert_eq!(orders(&mut player), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn subtitles_can_be_left_out_as_long_as_there_is_a_voice() {
    let mut player = talker(talk(), SIZE);
    player.view.settings.feedback.subtitles = false;
    player.wait(0.0);
    assert_eq!(player.find("LBL_MESSAGE"), None);
    for talk in [ConversationView { is_voiced: false, ..talk() }, question(2)] {
        player.game.conversation = Some(talk);
        player.wait(0.0);
        assert_eq!(player.text("LBL_MESSAGE"), LINE);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_computer_shows_who_uses_it_and_what_the_party_has() {
    let mut player = talker(ConversationView { computer: computer(false), ..question(3) }, SIZE);
    assert_eq!(player.screen(), "computer");
    assert_eq!(player.output.hum, Some(Hum { sound: "computer_lp_04", volume: 30 }));
    let values = ["LBL_COMP_SKILL_VAL", "LBL_REP_SKILL_VAL", "LBL_COMP_SPIKES_VAL", "LBL_REP_UNITS_VAL"];
    assert_eq!(values.map(|label| player.text(label)), ["7", "3", "12", "5"]);
    assert_eq!(player.text("LB_MESSAGE"), LINE);
    player.press_row("LB_REPLIES", 2);
    assert_eq!(orders(&mut player), [Command::ChooseReply { index: 2 }]);

    // Its camera has only a way back.
    player.game.conversation = Some(ConversationView { computer: computer(true), ..question(1) });
    player.wait(0.0);
    assert_eq!((player.screen(), player.output.hum), ("computercamera".into(), None));
    player.key(ENTER);
    assert_eq!(orders(&mut player), [Command::ChooseReply { index: 0 }]);
    player.game.conversation = None;
    player.wait(0.0);
    assert_eq!((player.screen(), player.find("BTN_CHAR1").is_some()), ("mipc2".into(), true));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_defeat_is_told_once_and_leads_to_the_main_menu() {
    let mut player = fighter();
    let ending = |is_defeat, is_over| Some(EndingView { is_defeat, speed: 0.2, is_over });
    player.game.ending = ending(true, false);
    player.wait(0.0);
    let text = player.string(42351);
    assert_eq!((player.text("LB_MESSAGE"), player.find("BTN_CHAR1")), (text, None));
    player.press("BTN_OK");
    player.wait(0.0);
    assert_eq!((orders(&mut player), player.screen()), (vec![Command::SkipMovie], "mipc2".into()));
    player.game.ending = ending(true, true);
    player.wait(0.0);
    player.wait(0.0);
    assert_eq!(player.commands(), [ProgramCommand::ToMainMenu]);

    // A script can end the game, too.
    let mut player = fighter();
    player.game.ending = ending(false, false);
    player.wait(0.0);
    assert_eq!((player.screen(), player.find("BTN_CHAR1").is_some()), ("mipc2".into(), true));
    player.game.ending = ending(false, true);
    player.wait(0.0);
    assert_eq!(player.commands(), [ProgramCommand::ToMainMenu]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_race_leaves_only_the_pause() {
    let mut player = fighter();
    let place = Place::default();
    let rider = MinigameRider {
        object: LEADER,
        place,
        velocity: Vec3::ZERO,
        radius: 1.0,
        hit_points: 1,
        max_hit_points: 1,
        is_trigger: false,
    };
    player.game.minigame = Some(MinigameView {
        kind: MinigameKind::Race,
        player: rider,
        offset: Vec3::ZERO,
        limits: [Vec3::ZERO; 2],
        speed: 0.0,
        others: Vec::new(),
        obstacles: Vec::new(),
        guns: Vec::new(),
    });
    player.wait(0.0);
    let of_display = ["BTN_CHAR1", "BTN_EQU", "TB_PAUSE", "LBL_NAME", "BTN_ACTION0", "LBL_MAP", "LBL_CMBTMSG"];
    assert_eq!(of_display.map(|tag| player.find(tag).is_some()), [false; 7]);
    // The space bar, which otherwise pauses the game, shifts the gears.
    player.key(0x39);
    assert_eq!(orders(&mut player), []);
    player.key(ESCAPE);
    assert_eq!(orders(&mut player), [Command::SetPaused(true)]);
    player.wait(0.0);
    assert!(player.find("LBL_PAUSEREASON").is_some(), "the box says why");
    player.key(ESCAPE);
    assert_eq!(orders(&mut player), [Command::SetPaused(false)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn credits_of_the_game_come_as_the_game_says() {
    let mut player = fighter();
    let credits = |rolled| CreditsView { text: Words::Own("A\nB".into()), opacity: 0.5, rolled, is_transparent: false };
    player.game.credits = Some(credits(None));
    player.wait(0.0);
    assert_eq!((player.screen(), player.text("LB_CREDITS")), ("credits".into(), "A\nB".into()));
    let top = |player: &mut Player, rolled| {
        player.game.credits = Some(credits(Some(rolled)));
        player.wait(0.0);
        player.wait(0.0);
        player.rows("LB_CREDITS")[0].place.min.y
    };
    // From 40 to the height of all its lines above that: 22 before, two, and 22 behind, less the 400 that are shown.
    let [first, half, last] = [0.0, 0.5, 1.0].map(|rolled| top(&mut player, rolled));
    assert!(first > half && half > last && ((first + last) / 2.0 - half).abs() < 2.0, "{first} {half} {last}");
    player.key(ENTER);
    assert_eq!(orders(&mut player), [Command::SkipMovie]);
    player.game.credits = None;
    player.wait(0.0);
    assert_eq!(player.screen(), "mipc2");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_held_key_says_how_to_find_out_about_keys() {
    let mut player = fighter();
    player.game.playing.fight = None;
    player.wait(0.0);
    assert_eq!(player.find("LBL_CMBTMODEMSG"), None);
    // The key of row 25 in the table is T.
    player.act(&[Input::KeyDown { key: 0x14, is_repeat: false }]);
    let help = player.string(48458);
    assert_eq!(player.text("LBL_CMBTMODEMSG"), help);
    player.act(&[Input::KeyUp(0x14)]);
    assert_eq!(player.find("LBL_CMBTMODEMSG"), None);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_way_out_lies_below_what_somebody_calls_out() {
    let mut player = fighter();
    player.game.playing.way_out = Some(WayOutView { name: Words::Own("Planet - Place".into()), is_open: true });
    player.wait(0.0);
    let top = |player: &Player, tag| player.find(tag).expect("a text").place.min.y;
    assert_eq!((player.text("LBL_DESCRIPTION"), top(&player, "LBL_DESCRIPTION")), ("Place".into(), 80.0 + 9.0));
    player.game.bark = Some(BarkView { speaker: FRIEND, text: LINE.into(), place: None });
    player.wait(0.0);
    player.wait(0.0);
    let bark = player.find("LBL_BARKTEXT").expect("a bark").place;
    assert_eq!((bark.min, bark.max.x), (Vec2::new(48.0 + 5.0, 140.0 + 5.0), 48.0 + 462.0 - 5.0));
    assert_eq!(top(&player, "LBL_DESCRIPTION"), bark.max.y + 5.0 + 9.0);
    // Without the small map beside it the bubble is wider, and a script can put it anywhere.
    player.view.settings.feedback.mini_map = false;
    player.game.bark.as_mut().expect("a bark").place = Some([-1, 300]);
    player.wait(0.0);
    let bark = player.find("LBL_BARKTEXT").expect("a bark").place;
    assert_eq!((bark.min, bark.max.x), (Vec2::new(53.0, 305.0), 1024.0 - 53.0));
    (player.game.bark, player.game.playing.way_out) = (None, None);
    player.wait(0.0);
    assert_eq!((player.find("LBL_BARKTEXT"), player.find("LBL_DESCRIPTION")), (None, None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn pictures_of_conversations() {
    let fade = FadeView { color: Vec3::X, opacity: 0.25, text: None };
    for size in [[640, 480], [1024, 768], [1280, 720], [1920, 1080], [3440, 1440]] {
        talker(ConversationView { fade: Some(fade.clone()), ..talk() }, size).show("talk-line");
        talker(question(3), size).show("talk-replies");
        talker(ConversationView { computer: computer(false), ..question(3) }, size).show("talk-computer");
        talker(ConversationView { computer: computer(true), ..question(1) }, size).show("talk-camera");
        let mut player = Player::with(Shipped::k1(), Playing::default(), size, fight(), field());
        player.game.bark = Some(BarkView { speaker: FRIEND, text: LINE.into(), place: None });
        player.game.playing.way_out = Some(WayOutView { name: Words::Own("Planet - Place".into()), is_open: false });
        player.wait(0.0);
        player.wait(1.0);
        player.show("play-bark");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn pictures_of_a_fight() {
    for size in [[640, 480], [800, 600], [1024, 768], [1280, 720], [1920, 1080], [3440, 1440]] {
        let mut player = Player::with(Shipped::k1(), Playing::default(), size, fight(), field());
        player.wait(1.0);
        player.show("play-fight");
    }
    let mut player = fighter();
    player.key(SPACE);
    player.point_at("LBL_ACTION1");
    player.wait(0.0);
    player.wait(1.1);
    player.show("play-paused");
    player.key(SPACE);
    for text in [RisingText::Harm(7), RisingText::Experience(50)] {
        player.notices.push(Notice::Rising { object: ENEMY, text });
    }
    tell(&mut player, Gains { credits: 100, experience: 50, journal: true, light: 2, ..Gains::default() });
    player.wait(0.3);
    player.show("play-gains");
    player.press("BTN_OK");
    player.game.playing.lessons = 0;
    player.notices.push(Notice::Lesson(Lesson(33)));
    player.wait(0.0);
    player.show("play-lesson");
}
