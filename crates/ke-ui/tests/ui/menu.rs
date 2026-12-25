//! What the player does in the menu of a running game, and what comes of it.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    ChoiceOfParty, Command, DrawItem, ItemCommand, ItemView, Lesson, MenuView, ObjectId, PartyCommand, ProgramCommand,
    PropertyView, QuestOrder, Words,
};
use ke_math::Vec2;
use ke_ui::menu::{Abilities, Character, Equipment, Inventory, Journal, Map, Messages, Options, PartySelection};
use ke_ui::{Input, Look, Screen, Sound, Ui, item};

use crate::party::{
    self, BELT, DROID, FRIEND, HERO, NOTE, OTHER_ROBE, PLATE, ROBE, SHORT_SWORD, STAFF, SWORD, SYRINGE,
};
use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

const OTHER_SWORD: ObjectId = ObjectId::new(0x400);

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const TAB: u8 = 0x0F;
const Q: u8 = 0x10;
const E: u8 = 0x12;
const M: u8 = 0x32;
const UP: u8 = 0xC8;

fn open(page: impl Screen + 'static) -> Player {
    open_with(page, party::menu())
}

fn open_with(page: impl Screen + 'static, menu: MenuView) -> Player {
    let mut player = Player::with(Shipped::k1(), page, SIZE, party::game(menu), Scenery::default());
    // The game stands still from now on.
    assert_eq!(player.orders(), [Command::SetPaused(true)]);
    player
}

/// Every page of the menu, open and filled.
fn every_page() -> Vec<Player> {
    let mut list = open(Equipment::default());
    list.press("BTN_INV_WEAP_R");
    let mut powers = open(Abilities::default());
    powers.press("BTN_POWERS");
    let mut feats = open(Abilities::default());
    feats.press("BTN_FEATS");
    let mut notices = open(Messages);
    notices.press("BTN_SHOW");
    let mut quest_items = open(Journal::default());
    quest_items.press("BTN_QUESTITEMS");
    let mut style = open(Character::default());
    style.press("BTN_SCRIPTS");
    vec![
        open(Equipment::default()),
        list,
        open(Inventory::default()),
        open(Character::default()),
        style,
        open(Abilities::default()),
        powers,
        feats,
        open(Messages),
        notices,
        open(Journal::default()),
        quest_items,
        open(Map::default()),
        open(PartySelection::default()),
        open(Options::default()),
    ]
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_finds_its_controls_and_pictures() {
    let pages = every_page();
    for player in &pages {
        // Faces in the layouts that the party's take the place of.
        player.finds_everything_but(&["po_no", "po_mzaalbar", "po_mhk47"]);
        player.names_everything();
    }
    let mut layouts: Vec<String> = pages.iter().map(Player::screen).collect();
    layouts.sort();
    layouts.dedup();
    assert_eq!(layouts.len(), 11, "{layouts:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_lies_on_the_display() {
    for mut player in every_page() {
        player.keeps_everything_on_the_display();
    }
}

fn menu(player: &mut Player) -> &mut MenuView {
    Arc::make_mut(&mut player.game.menu)
}

fn put_on(item: ObjectId, slot: u8) -> Command {
    Command::Item(ItemCommand::PutOn { creature: HERO, item, slot: Some(slot) })
}

fn take_off(item: ObjectId) -> Command {
    Command::Item(ItemCommand::TakeOff { creature: HERO, item })
}

/// The words of the box on top of the page. Closes it.
fn told(player: &mut Player) -> String {
    assert_eq!(player.screen(), "confirm");
    let text = player.text("LB_MESSAGE");
    player.press("BTN_OK");
    text
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_bar_and_its_keys_lead_from_page_to_page() {
    let mut player = open(Equipment::default());
    // Leaving the journal says what has been read there.
    menu(&mut player).quests.quests[0].is_new = false;
    let pages = [
        ("BTN_INV", "inventory"),
        ("BTN_CHAR", "character"),
        ("BTN_ABI", "abilities"),
        ("BTN_MSG", "messages"),
        ("BTN_JOU", "journal"),
        ("BTN_MAP", "map"),
        ("BTN_OPT", "optionsingame"),
        ("BTN_EQU", "equip"),
    ];
    for (number, (button, layout)) in (1..).zip(pages) {
        player.press(button);
        assert_eq!(player.interface.open_layouts().collect::<Vec<_>>(), [layout]);
        assert_eq!(player.orders(), [Command::ShowPage(Some(number % 8))]);
    }
    // They go around.
    for (key, layout) in [(Q, "optionsingame"), (E, "equip"), (E, "inventory"), (M, "map")] {
        player.key(key);
        assert_eq!(player.interface.open_layouts().collect::<Vec<_>>(), [layout]);
    }
    player.orders();
    player.sounds();
    // The key of the page on show closes it.
    player.key(M);
    assert_eq!(player.interface.open_layouts().count(), 0);
    assert_eq!(player.orders(), [Command::ShowPage(None), Command::SetPaused(false)]);
    assert_eq!(player.sounds(), [Sound::CLOSE]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn what_is_lit_is_put_on_until_the_player_decides() {
    let mut player = open(Equipment::default());
    let [none, worn, body, belt] = [363, 32346, 31380, 31382].map(|text| player.string(text));
    // The body comes first. The list shows what is worn there and what else would fit.
    assert_eq!(player.text("LBL_SLOTNAME"), body);
    let list = format!("{none}|Robe of a pupil ({worn})|Robe of a knight|Plate that weighs a lot");
    assert_eq!(player.text("LB_ITEMS"), list);
    player.point_at("BTN_INV_BELT");
    assert_eq!((player.text("LBL_SLOTNAME"), player.text("LB_ITEMS")), (belt, format!("{none}|Belt with a hook")));

    player.press("BTN_INV_BODY");
    assert_eq!((player.find("BTN_INV_BELT"), player.find("BTN_CHANGE1")), (None, None));
    assert_eq!(player.orders(), []);
    player.point_at_row("LB_ITEMS", 2);
    assert_eq!(player.orders(), [put_on(OTHER_ROBE, 1)]);
    party::wear(menu(&mut player), 1, Some(OTHER_ROBE));
    // Something that the hero can't wear only says so.
    player.point_at_row("LB_ITEMS", 3);
    assert_eq!((player.orders(), player.text("LBL_CANTEQUIP")), (vec![], player.string(38450)));
    assert_eq!(player.text("LBL_DEF"), "");
    player.press("BTN_EQUIP");
    assert_eq!(player.find("BTN_INV_BELT"), None, "the list is still there");
    // Going back restores what was there.
    player.key(ESCAPE);
    assert_eq!((player.orders(), player.screen().as_str()), (vec![put_on(ROBE, 1)], "equip"));
    party::wear(menu(&mut player), 1, Some(ROBE));

    player.press("BTN_INV_BODY");
    player.point_at_row("LB_ITEMS", 0);
    assert_eq!(player.orders(), [take_off(ROBE)]);
    party::wear(menu(&mut player), 1, None);
    player.click();
    assert_eq!(player.orders(), [], "a click keeps it");
    assert!(player.find("BTN_INV_BELT").is_some());
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_staff_takes_the_left_hand_and_gives_it_back() {
    let mut player = open(Equipment::default());
    player.press("BTN_INV_WEAP_R");
    player.point_at_row("LB_ITEMS", 2);
    assert_eq!(player.orders(), [put_on(STAFF, 4)]);
    party::wear(menu(&mut player), 5, None);
    party::wear(menu(&mut player), 4, Some(STAFF));
    player.point_at_row("LB_ITEMS", 1);
    assert_eq!(player.orders(), [put_on(SWORD, 4), put_on(SHORT_SWORD, 5)]);
    party::wear(menu(&mut player), 4, Some(SWORD));
    party::wear(menu(&mut player), 5, Some(SHORT_SWORD));
    // Without a weapon in the right hand the left one is empty, too.
    player.point_at_row("LB_ITEMS", 0);
    assert_eq!(player.orders(), [take_off(SHORT_SWORD), take_off(SWORD)]);
    party::wear(menu(&mut player), 5, None);
    party::wear(menu(&mut player), 4, None);
    player.press("BTN_BACK");
    assert_eq!(player.orders(), [put_on(SWORD, 4), put_on(SHORT_SWORD, 5)]);
    party::wear(menu(&mut player), 4, Some(SWORD));
    party::wear(menu(&mut player), 5, Some(SHORT_SWORD));
    // A sword of the same size leaves the left hand alone.
    menu(&mut player).people[0].places[3].choices[0].item = OTHER_SWORD;
    menu(&mut player).items.push(party::item(OTHER_SWORD, "Another sword", "iw_lngswrd_001", 2));
    player.press("BTN_INV_WEAP_R");
    player.point_at_row("LB_ITEMS", 2);
    player.key(ESCAPE);
    assert_eq!(player.orders(), [put_on(OTHER_SWORD, 4), put_on(SWORD, 4)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_key_for_the_next_leader_leads_through_a_description() {
    let mut player = open(Equipment::default());
    let robe = menu(&mut player).items.iter_mut().find(|item| item.object == OTHER_ROBE).expect("a robe");
    robe.description = Words::Own("word ".repeat(400));
    player.press("BTN_INV_BODY");
    player.point_at_row("LB_ITEMS", 2);
    player.orders();
    let top = |player: &Player| player.rows("LB_DESC")[0].place.min.y;
    let before = top(&player);
    player.key(TAB);
    assert!(top(&player) < before);
    assert_eq!(player.orders(), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_place_says_why_nothing_goes_there() {
    let mut player = open(Equipment::default());
    player.press("BTN_INV_HEAD");
    assert_eq!(told(&mut player), player.string(42345));
    menu(&mut player).people[0].places[1].refusal = Some(42346);
    player.press("BTN_INV_BODY");
    assert_eq!(told(&mut player), player.string(42346));
    assert!(player.find("BTN_INV_BODY").is_some());
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_option_hides_what_nobody_here_can_wear() {
    let mut player = open(Equipment::default());
    player.view.settings.feedback.hide_unequippable = true;
    player.wait(0.0);
    assert_eq!(player.rows("LB_ITEMS").len(), 3);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_inventory_shows_one_kind_after_the_other() {
    let mut player = open(Inventory::default());
    let title = player.string(32171);
    let worn = player.string(32346);
    let kinds = [
        (41822, 10),
        (42165, 1),
        (41818, 1),
        // Everything that is worn or could be.
        (41821, 8),
        (41819, 1),
        (41820, 1),
    ];
    assert_eq!(player.rows("LB_ITEMS")[0].name, format!("Robe of a pupil ({worn})"));
    for (kind, count) in kinds {
        assert_eq!(player.text("LBL_INV"), format!("{title} - {}", player.string(kind)));
        assert_eq!(player.rows("LB_ITEMS").len(), count, "{}", player.string(kind));
        player.press("BTN_QUESTITEMS");
    }
    assert_eq!(player.rows("LB_ITEMS").len(), 10);
    // The kind is the same the next time.
    player.press("BTN_QUESTITEMS");
    player.press("BTN_MAP");
    player.press("BTN_INV");
    assert_eq!(player.text("LB_ITEMS"), "Belt with a hook");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_item_is_used_with_a_click() {
    let mut player = open(Inventory::default());
    player.press_row("LB_ITEMS", 4);
    assert_eq!(player.orders(), [Command::Item(ItemCommand::Use(SYRINGE))]);
    // The list stays where it is when there is one less.
    let place = player.rows("LB_ITEMS")[4].place;
    menu(&mut player).items[1].count = 11;
    menu(&mut player).has_used_item = true;
    player.wait(0.0);
    assert_eq!(player.rows("LB_ITEMS")[4].place, place);
    player.press("BTN_USEITEM");
    assert_eq!(told(&mut player), player.string(42409));
    menu(&mut player).has_used_item = false;
    menu(&mut player).items[1].refusal = Some(42499);
    player.press("BTN_USEITEM");
    assert_eq!(told(&mut player), player.string(42499));
    assert_eq!(player.orders(), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn new_things_stop_being_new_once_they_were_looked_at() {
    let mut player = open(Inventory::default());
    let note = menu(&mut player).items.iter().position(|item| item.object == NOTE).expect("a note");
    menu(&mut player).items[note].is_new = true;
    player.point_at_row("LB_ITEMS", 3);
    assert_eq!(player.orders(), []);
    player.key(ESCAPE);
    let seen = Command::Item(ItemCommand::See(BELT));
    assert_eq!(player.orders(), [Command::ShowPage(None), seen, Command::SetPaused(false)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_pages_explain_themselves_to_somebody_new() {
    let new = |page: &str| {
        let mut player = open(Messages);
        player.game.playing.lessons = 0;
        player.press(page);
        player.orders();
        player
    };
    let mut player = new("BTN_INV");
    assert_eq!((player.screen().as_str(), player.text("LB_MESSAGE")), ("confirm", player.string(42136)));
    player.press("BTN_OK");
    assert_eq!(player.screen(), "inventory");
    // The way home does nothing else as long as it is explained.
    let mut player = new("BTN_MAP");
    player.press("BTN_OK");
    player.game.playing.lessons = 1 << 13;
    player.press("BTN_RETURN");
    assert_eq!(player.orders(), [Command::EndLesson(Lesson(39))]);
    player.press("BTN_OK");
    player.game.playing.lessons |= 1 << 39;
    player.press("BTN_RETURN");
    assert_eq!(told(&mut player), player.string(38451));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_portrait_gives_somebody_else_the_lead() {
    let lead = |member| [Command::Lead { member }];
    let mut player = open(Character::default());
    player.press("BTN_CHANGE1");
    assert_eq!(player.orders(), lead(FRIEND));
    player.press("BTN_CHANGE2");
    assert_eq!(player.orders(), lead(DROID));
    player.key(TAB);
    assert_eq!(player.orders(), lead(FRIEND));
    assert_eq!(player.text("LBL_NAME"), "Kell Vorn", "the page waits for the game");
    // Whoever has fallen can't lead.
    menu(&mut player).people[1].hit_points.value = 0;
    player.key(TAB);
    assert_eq!(player.orders(), lead(DROID));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn at_home_a_portrait_shows_somebody_else() {
    let mut player = open_with(Character::default(), MenuView { is_home: true, ..party::menu() });
    let portraits = |player: &Player| ["BTN_CHANGE1", "BTN_CHANGE2"].map(|tag| player.text(tag));
    let change = player.string(38693);
    let named = |names: [&str; 2]| names.map(|name| format!("{change}: {name}"));
    assert_eq!(portraits(&player), named(["Bree", "T9"]));
    player.press("BTN_CHANGE2");
    assert_eq!((player.text("LBL_NAME"), portraits(&player)), ("T9".into(), named(["Bree", "Kell Vorn"])));
    player.key(TAB);
    assert_eq!(player.text("LBL_NAME"), "Kell Vorn");
    player.press("BTN_CHARRIGHT");
    assert_eq!(portraits(&player), named(["T9", "Bree"]));
    assert_eq!(player.orders(), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_sheet_shows_the_numbers_of_a_character() {
    let mut player = open(Character::default());
    let classes = [353, 134].map(|class| player.string(class));
    assert_eq!(["LBL_CLASS1", "LBL_CLASS2"].map(|tag| player.text(tag)), classes, "the newest class comes first");
    let expected = [
        ("LBL_LEVEL1", "3"),
        ("LBL_LEVEL2", "4"),
        ("LBL_VITALITY_STAT", "80/72"),
        ("LBL_FORCE_STAT", "31/40"),
        ("LBL_DEFENSE_STAT", "19"),
        ("LBL_STR", "18"),
        ("LBL_STR_MOD", "+4"),
        ("LBL_INT_MOD", "0"),
        ("LBL_WIS_MOD", "-2"),
        ("LBL_FORTITUDE_STAT", "6"),
        ("LBL_EXPERIENCE_STAT", "21000"),
        ("LBL_NEEDED_XP", "28000"),
    ];
    for (tag, value) in expected {
        assert_eq!(player.text(tag), value, "{tag}");
    }
    menu(&mut player).people[0].force_points = None;
    menu(&mut player).people[0].next_level = None;
    player.wait(0.0);
    for tag in ["LBL_FORCE", "LBL_FORCE_STAT", "LBL_NEEDED_XP", "LBL_NEXT_LEVEL"] {
        assert_eq!(player.text(tag), "", "{tag}");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_has_learned_enough_goes_up_a_level() {
    let mut player = open(Character::default());
    assert_eq!((player.find("BTN_LEVELUP"), player.find("BTN_AUTO")), (None, None));
    menu(&mut player).people[0].can_level_up = true;
    menu(&mut player).people[0].possible_level = 9;
    player.wait(0.0);
    player.press("BTN_LEVELUP");
    assert_eq!(player.orders(), [Command::LevelUp(HERO)]);
    player.press("BTN_AUTO");
    let question = player.string(36811).replace("<CUSTOM0>", "7").replace("<CUSTOM1>", "9");
    assert_eq!(player.text("LB_MESSAGE"), question);
    player.press("BTN_CANCEL");
    assert_eq!(player.orders(), []);
    player.press("BTN_AUTO");
    player.press("BTN_OK");
    assert_eq!(player.orders(), [Command::Party(PartyCommand::LevelUp(HERO))]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_figure_turns_while_it_is_held() {
    let mut player = open(Character::default());
    let turn = |player: &mut Player| {
        let items = player.drawing().items;
        let stage =
            items.into_iter().find_map(|item| if let DrawItem::Stage(view) = item { Some(view.stage) } else { None });
        stage.expect("a stage").models[1].turn
    };
    assert_eq!(turn(&mut player), -90.0);
    player.point_at("BTN_3DCHAR");
    player.act(&[Input::ButtonDown]);
    player.wait(0.01);
    assert_eq!(turn(&mut player), -100.0, "at once");
    player.wait(0.05);
    assert_eq!(turn(&mut player), -100.0);
    player.wait(0.05);
    assert_eq!(turn(&mut player), -110.0);
    player.act(&[Input::ButtonUp]);
    player.wait(1.0);
    assert_eq!(turn(&mut player), -110.0);
    // The right button turns it back.
    player.act(&[Input::RightButtonDown]);
    player.wait(0.05);
    player.act(&[Input::RightButtonUp]);
    player.wait(1.0);
    assert_eq!(turn(&mut player), -100.0);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_abilities_are_shown_with_their_numbers() {
    let mut player = open(Abilities::default());
    let numbers = |player: &Player| ["LBL_RANKVAL", "LBL_BONUSVAL", "LBL_TOTALVAL"].map(|tag| player.text(tag));
    assert_eq!(player.rows("LB_ABILITY").len(), 8);
    assert_eq!(numbers(&player), ["0", "+1", "1"]);
    player.press_row("LB_ABILITY", 2);
    assert_eq!(numbers(&player), ["2", "+1", "3"]);

    player.press("BTN_POWERS");
    assert_eq!(
        (player.text("LBL_NAME"), numbers(&player)),
        (player.string(269), ["25", "-5", "20"].map(str::to_owned))
    );
    player.press_row("LB_ABILITY", 2);
    assert_eq!(numbers(&player), ["20", "+4", "24"]);
    player.press("BTN_FEATS");
    assert_eq!(numbers(&player), ["", "", ""]);
    // The page shows feats again the next time.
    player.press("BTN_MAP");
    player.press("BTN_ABI");
    assert_eq!(player.text("LBL_NAME"), player.string(151));
    // Each list remembers what was chosen in it.
    player.press_row("LB_ABILITY", 1);
    let chosen = player.text("LBL_NAME");
    player.press("BTN_SKILLS");
    assert_eq!(numbers(&player), ["0", "+1", "1"]);
    player.press("BTN_FEATS");
    assert_eq!((player.text("LBL_NAME"), chosen), (player.string(152), player.string(152)));
    // Whoever doesn't use the Force has no way to powers.
    player.press("BTN_POWERS");
    menu(&mut player).people[0].force_points = None;
    player.wait(0.0);
    assert_eq!((player.find("BTN_POWERS"), player.rows("LB_ABILITY").len()), (None, 8));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn what_was_said_can_be_read_again() {
    let mut player = open(Messages);
    let [title, talk, notices] = [1563, 371, 42167].map(|text| player.string(text));
    assert_eq!(player.text("LBL_MESSAGES"), format!("{title} - {talk}"));
    let lines = player.rows("LB_DIALOG");
    assert_eq!((lines[0].name.as_str(), lines[2].name.as_str()), ("Bree: I don't like this.", "The door closes."));
    assert_eq!(player.find("LB_MESSAGES"), None);
    player.press("BTN_SHOW");
    assert_eq!(player.text("LBL_MESSAGES"), format!("{title} - {notices}"));
    assert_eq!((player.rows("LB_MESSAGES").len(), player.find("LB_DIALOG")), (3, None));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn quests_are_read_and_sorted() {
    let mut player = open(Journal::default());
    let sort = |ended, order| Command::Party(PartyCommand::SortQuests { ended, order });
    let read = |tag: &str| Command::Party(PartyCommand::ReadQuest(tag.into()));
    let [active, ended, received] = [32178, 32177, 32173].map(|text| player.string(text));
    assert_eq!(player.text("LBL_TITLE"), format!("{active} - {received}"));
    let planet = player.string(32211);
    assert!(player.text("LBL_ITEM_DESCRIPTION").starts_with(&format!("{planet}:")));
    player.press("BTN_SORT");
    assert_eq!(player.orders(), [sort(false, QuestOrder::Name)]);
    // The new entry has been on show, so it isn't new any more once the other list comes.
    player.press("BTN_SWAPTEXT");
    assert_eq!(player.orders(), [read("door")]);
    let name = player.string(32174);
    assert_eq!(
        (player.text("LBL_TITLE"), player.text("LB_ITEMS")),
        (format!("{ended} - {name}"), "The first steps".into())
    );
    player.press("BTN_SORT");
    assert_eq!(player.orders(), [sort(true, QuestOrder::Priority)]);
    player.press("BTN_QUESTITEMS");
    assert_eq!((player.screen().as_str(), player.text("LB_ITEMS").as_str()), ("questitem", "Note with a number on it"));
    player.key(ESCAPE);
    assert_eq!(player.screen(), "journal");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_companion_learns_another_way_to_fight() {
    let mut player = open(Character::default());
    menu(&mut player).people[0].style = 5;
    player.press("BTN_SCRIPTS");
    let on = |player: &Player| player.rows("LST_AIState").iter().position(|row| row.is_on == Some(true));
    assert_eq!(on(&player), Some(2));
    player.point_at_row("LST_AIState", 0);
    player.click();
    assert_eq!((player.orders(), player.screen().as_str()), (vec![], "scriptselect"));
    player.press("BTN_Accept");
    let style = Command::Party(PartyCommand::SetStyle { creature: HERO, style: 0 });
    assert_eq!((player.orders(), player.screen().as_str()), (vec![style], "character"));
    player.press("BTN_SCRIPTS");
    player.press("BTN_Back");
    assert_eq!(player.orders(), []);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_notes_of_the_map_are_read_one_by_one() {
    let mut player = open(Map::default());
    let note = player.string(349);
    let shown = |player: &Player| player.text("LBL_MapNote");
    assert_eq!((player.text("LBL_Area"), shown(&player)), ("Somewhere below".into(), format!("{note}: A door")));
    player.press("BTN_DOWN");
    assert_eq!(shown(&player), format!("{note}: The way out"));
    player.press("BTN_UP");
    player.key(UP);
    assert_eq!(shown(&player), format!("{note}: A shop"));
    // One of them is chosen where it lies.
    let [up, down] = ["BTN_UP", "BTN_DOWN"].map(|tag| player.find(tag).expect("a button").place.min);
    let scale = (down.x - up.x) / (551.0 - 70.0);
    let spot = up + scale * Vec2::new(95.0 + 60.0 - 70.0, 118.0 + 62.0 - 382.0);
    player.act(&[Input::PointerMoved(spot), Input::ButtonDown, Input::ButtonUp]);
    assert_eq!(shown(&player), format!("{note}: A door"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_arrow_on_the_map_points_where_the_leader_looks() {
    let mut player = open(Map::default());
    // Nearly to the right. Whole quarters are turned inside the same corners.
    player.game.map.as_mut().expect("a map").heading = 1.0;
    let arrow = player.picture("mm_barrow");
    let quad = player.drawing().items.into_iter().find_map(|item| match item {
        DrawItem::Quad(quad) if quad.image == arrow => Some(quad),
        _ => None,
    });
    let [top_left, _, bottom_right, top_right] = quad.expect("an arrow").corners;
    // The tip is at the top of the picture.
    let tip = (top_left + top_right) / 2.0 - (top_left + bottom_right) / 2.0;
    assert!(tip.x > 10.0 && tip.y.abs() < 1.0, "{tip:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_map_leads_to_the_party_and_home() {
    let mut player = open(Map::default());
    player.press("BTN_PRTYSLCT");
    assert_eq!(player.screen(), "partyselection");
    player.key(ESCAPE);
    assert_eq!(player.orders(), [Command::Party(PartyCommand::Keep)]);
    player.press("BTN_RETURN");
    assert_eq!(told(&mut player), player.string(38451));
    let map = player.game.map.as_mut().expect("a map");
    (map.choice_refusal, map.way_home, map.way_home_question) = (Some(38453), Some(38545), Some(38546));
    player.press("BTN_PRTYSLCT");
    assert_eq!(told(&mut player), player.string(38453));
    assert_eq!(player.text("BTN_RETURN"), player.string(38545));
    player.press("BTN_RETURN");
    player.press("BTN_CANCEL");
    assert_eq!((player.orders(), player.screen().as_str()), (vec![], "map"));
    player.press("BTN_RETURN");
    player.press("BTN_OK");
    let script = ResRef::new("k_sup_gohawk").expect("a name");
    let home = Command::RunScript { script, object: ObjectId::INVALID };
    assert_eq!(player.orders(), [Command::ShowPage(None), home, Command::SetPaused(false)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn two_companions_come_along() {
    let mut player = open(PartySelection::default());
    let [add, remove, not_now] = [38455, 38456, 42376].map(|text| player.string(text));
    let is_chosen = |player: &Player, number: usize| {
        player.find(&format!("BTN_NPC{number}")).expect("a companion").is_on == Some(true)
    };
    assert_eq!((player.text("LBL_COUNT"), is_chosen(&player, 0), is_chosen(&player, 7)), ("0".into(), true, true));
    player.point_at("BTN_NPC2");
    assert_eq!((player.text("LBL_NPC_NAME"), player.text("BTN_ACCEPT")), ("Tarn".into(), add));
    player.click();
    assert!(!is_chosen(&player, 2), "there is no place left");
    player.press("BTN_NPC7");
    assert!(!is_chosen(&player, 7));
    player.point_at("BTN_NPC2");
    player.press("BTN_ACCEPT");
    assert_eq!((player.text("BTN_ACCEPT"), player.text("LBL_COUNT")), (remove, "0".into()));
    player.press("BTN_NPC8");
    assert_eq!(told(&mut player), not_now);
    player.press("BTN_DONE");
    let choice = Command::Party(PartyCommand::Choose(vec![0, 2]));
    assert_eq!(player.orders(), [choice, Command::SetPaused(false)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_script_wants_an_answer_about_the_party() {
    let choice = Some(ChoiceOfParty { required: vec![2], can_keep: false });
    let mut player = open_with(PartySelection::default(), MenuView { choice, ..party::menu() });
    player.key(ESCAPE);
    assert_eq!(told(&mut player), player.string(42405));
    player.press("BTN_NPC2");
    assert_eq!(told(&mut player), player.string(42406));
    // One more could come along.
    player.press("BTN_DONE");
    assert_eq!(player.text("LB_MESSAGE"), player.string(38329));
    player.press("BTN_CANCEL");
    assert_eq!((player.orders(), player.screen().as_str()), (vec![], "partyselection"));
    player.press("BTN_NPC0");
    player.press("BTN_DONE");
    assert_eq!(player.text("LB_MESSAGE"), player.string(38328));
    player.press("BTN_OK");
    let choice = Command::Party(PartyCommand::Choose(vec![2, 0]));
    assert_eq!(player.orders(), [choice, Command::SetPaused(false)]);
    // Sometimes he may leave everything as it is.
    let choice = Some(ChoiceOfParty { required: vec![2], can_keep: true });
    let mut player = open_with(PartySelection::default(), MenuView { choice, ..party::menu() });
    player.key(ESCAPE);
    assert_eq!(player.orders(), [Command::Party(PartyCommand::Keep), Command::SetPaused(false)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_options_of_a_running_game_lead_on() {
    let mut player = open(Options::default());
    let pages = [
        ("BTN_LOADGAME", "saveload", 42300),
        ("BTN_SAVEGAME", "saveload", 42301),
        ("BTN_GAMEPLAY", "optgameplay", 48006),
        ("BTN_FEEDBACK", "optfeedback", 48537),
        ("BTN_AUTOPAUSE", "optautopause", 48572),
        ("BTN_GRAPHICS", "optgraphics", 48010),
        ("BTN_SOUND", "optsound", 48012),
    ];
    for (button, layout, help) in pages {
        player.point_at(button);
        assert_eq!(player.text("LB_DESC"), player.string(help));
        player.click();
        assert_eq!(player.screen(), layout);
        player.key(ESCAPE);
        assert_eq!(player.screen(), "optionsingame");
    }
    player.press("BTN_QUIT");
    assert_eq!(player.text("LB_MESSAGE"), player.string(42348));
    player.press("BTN_CANCEL");
    assert_eq!(player.commands(), []);
    player.press("BTN_QUIT");
    player.press("BTN_OK");
    assert_eq!(player.commands(), [ProgramCommand::ToMainMenu]);
}

fn property(property: u16, subtype: u16, cost: u16) -> PropertyView {
    PropertyView { property, subtype, cost, ..PropertyView::default() }
}

/// What the inventory says about an item. The words in braces are places in the table of all texts.
fn description(item: ItemView) -> (String, impl FnMut(&str) -> String) {
    let mut player = open_with(Inventory::default(), MenuView { items: vec![item], people: vec![], ..party::menu() });
    let text = player.text("LB_DESCRIPTION");
    let expand = move |text: &str| {
        let parts = text.split('{').map(|part| match part.split_once('}') {
            Some((number, rest)) => player.string(number.parse().expect("a number")) + rest,
            None => part.to_owned(),
        });
        parts.collect::<String>()
    };
    (text, expand)
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_weapon_says_what_it_takes_and_does() {
    let properties = vec![
        // Better by 2, 1 more damage of its own kind, 1d6 from fire, and dangerous twice as often.
        property(5, 0, 2),
        property(11, 2, 1),
        property(11, 8, 7),
        property(28, 0, 0),
        property(32, 1, 0),
        property(40, 5, 1),
        property(27, 1, 1),
        property(33, 0, 2),
        property(36, 3, 4),
        // The better of two of a kind counts.
        property(0, 0, 1),
        property(0, 0, 2),
        property(55, 0, 3),
        property(10, 1, 5),
    ];
    let sword = ItemView { properties, uses: vec![[5, 12]], ..party::item(STAFF, "Sword", "iw_lngswrd_001", 2) };
    let story = match &sword.description {
        Words::Own(story) => story.clone(),
        Words::Number(_) => unreachable!("the party's things have words of their own"),
    };
    let (text, mut expand) = description(sword);
    let expected = expand(concat!(
        "{38536}:\nWeapon Proficiency -  Melee Weapons\n\n",
        "{31385}: {38552}, 4-15\n\n",
        "{672}: +1-6 {736}\n\n",
        "{38571}:\n19-20,x2\n\n",
        "{38583}: {886} 25% {38574}, 6 {47878}, {49135} 10\n\n",
        "{38566}: +2\n+1 {1395} {31374}\n\n",
        "{41899}: 5/12\n\n",
        "{41935}: {951} +1, {740} -2\n\n",
        "{41936}: {326} +4\n\n",
        "{719}: {774}\n\n",
        "Blaster Bolt Deflection: +3\n\n",
    ));
    assert_eq!(text, expected + &story);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn armor_says_how_good_it_is() {
    let armor = ItemView {
        description: Words::default(),
        properties: vec![property(1, 0, 3), property(24, 2, 0), property(24, 3, 0)],
        ..party::item(PLATE, "Plate", "ia_class9_001", 43)
    };
    let (text, mut expand) = description(armor);
    let expected = expand("{38536}:\nArmor Proficiency -  Heavy\n\n\n{38593}: 12\n\n{42144}: +0\n\n{686}: ");
    assert!(text.starts_with(&expected), "{text}");
    assert!(text.ends_with(&expand("\n\n{32172}")), "it has no description");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_upgrade_says_what_it_adds() {
    let mut player = open(Adding);
    let expected = [
        format!("{}:", player.string(1545)),
        format!("{} +2, {} +2", player.string(375), player.string(31385)),
        format!("{}: {}, {}", player.string(672), player.string(38552), player.string(761)),
        String::new(),
    ];
    assert_eq!(player.text("LB_DESCRIPTION"), expected.join("\n"));
}

/// Shows what two properties add to an item.
struct Adding;

impl Screen for Adding {
    fn look(&self) -> Look {
        Look { layout: "inventory", stops_game: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let text = item::properties(ui, &[property(11, 1, 1), property(5, 0, 2)]);
        ui.description("LB_DESCRIPTION", text);
    }
}
