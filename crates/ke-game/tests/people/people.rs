//! What the pages of the menu say about the party.

use crate::common::goods::SWORD;
use crate::common::{Code, Play, resref};
use ke_formats::Game;
use ke_formats::objects::Portrait;
use ke_frame::{AbilityView, ClassView, MenuView, NumberView, ObjectId, PersonView, PowerView, SkillView, Words};
use ke_game::view;
use ke_rules::testing::sheet;
use ke_rules::{Alignment, FeatId, PowerId, Sheet, Skill};
use ke_script::Action;

fn menu(play: &Play) -> std::sync::Arc<MenuView> {
    view(&play.world, &play.content, &play.output).menu
}

fn only(play: &Play) -> PersonView {
    menu(play).people[0].clone()
}

/// Puts an effect that never ends on somebody. The numbers are the arguments of the action that makes it.
fn put(play: &mut Play, on: ObjectId, effect: Action, numbers: &[i32]) {
    let made = numbers.iter().rev().fold(Code::new(), |code, number| code.int(*number)).call(effect);
    let find = play.the(on);
    let code = Code::new().float(0.0).with_call(find).with_call(made).int(2).call(Action::ApplyEffectToObject);
    play.printed(on, code);
}

/// A mystic of level 2 on the dark side with some experience.
fn mystic() -> Sheet {
    let mut sheet = Sheet { alignment: Alignment::new(0), experience: 6000, ..sheet(3, 2) };
    sheet.classes[0].powers = vec![PowerId(1), PowerId(2), PowerId(3)];
    sheet.feats = vec![FeatId(1), FeatId(2), FeatId(4)];
    sheet.skills.set(Skill::Awareness, 3);
    sheet
}

#[test]
fn a_page_shows_what_somebody_is_and_what_changes_it() {
    let mut play = Play::with_rules(Game::K1);
    let hero = play.hero();
    play.object(hero).creature_mut().expect("a creature").sheet = mystic();
    play.object(hero).creature_mut().expect("a creature").membership.style = 4;
    let before = only(&play);
    assert_eq!((before.object, before.companion, before.tag.as_str()), (hero, None, "player"));
    assert_eq!((before.classes.as_slice(), before.alignment), (&[ClassView { class: 3, level: 2 }][..], 0));
    assert_eq!((before.experience, before.next_level, before.style), (6000, Some(3000), 4));
    assert_eq!((before.can_level_up, before.possible_level), (true, 4));
    assert_eq!(before.feats, [vec![1, 2], vec![4]]);
    let power = |power, cost, surcharge| PowerView { power, cost, surcharge, is_secret: false };
    assert_eq!(before.powers, [vec![power(1, 10, 8), power(2, 25, 19)], vec![power(3, 15, 0)]]);
    let awareness = before.skills[Skill::Awareness as usize];
    assert_eq!((before.skills.len(), awareness), (8, SkillView { rank: 3, bonus: 0 }));
    assert!(before.force_points.is_some() && before.abilities.iter().all(|ability| ability.score.change == 0));

    put(&mut play, hero, Action::EffectAbilityIncrease, &[1, 4]);
    put(&mut play, hero, Action::EffectACDecrease, &[2, 0, 8199]);
    put(&mut play, hero, Action::EffectSavingThrowIncrease, &[3, 1, 0]);
    put(&mut play, hero, Action::EffectTemporaryHitpoints, &[6]);
    let after = only(&play);
    let number = |value, change| NumberView { value, change };
    assert_eq!(after.abilities[1], AbilityView { score: number(14, 4), modifier: number(2, 4) });
    assert_eq!((after.abilities[0], after.saves[0]), (before.abilities[0], before.saves[0]));
    // What dexterity adds isn't counted as a change of the defence itself.
    assert_eq!(after.defence, number(before.defence.value, -2));
    assert_eq!(after.saves[2], number(before.saves[2].value + 1, 1));
    assert_eq!(after.hit_points, number(16, 6));
}

#[test]
fn everybody_has_a_face_that_gets_darker() {
    let mut play = Play::with_rules(Game::K1);
    play.table("portraits", "2DA V2.0\n\nbaseresref baseresrefe\n0 **** ****\n1 po_hero po_hero1\n2 po_friend ****\n");
    let (hero, friend) = (play.hero(), play.fighter("friend", 3.0));
    play.printed(friend, Code::new().object(0).int(6).call(Action::AddAvailableNPCByObject));
    play.world.party.companions[6].object = friend;
    for (id, row, alignment) in [(hero, 1, 50), (friend, 2, 35)] {
        let creature = play.object(id).creature_mut().expect("a creature");
        (creature.portrait, creature.sheet.alignment) = (Portrait::Row(row), Alignment::new(alignment));
    }
    let faces = |play: &Play| {
        let shown = view(&play.world, &play.content, &play.output);
        let companion = shown.menu.companions[6].clone().expect("a friend");
        [shown.party[0].portrait.to_string(), shown.menu.people[0].portrait.clone(), companion.portrait]
    };
    assert_eq!(faces(&play), ["po_hero", "po_hero", "po_friend"]);
    play.object(hero).creature_mut().expect("a creature").sheet.alignment = Alignment::new(35);
    assert_eq!(faces(&play), ["po_hero1", "po_hero1", "po_friend"], "there is only one picture of the friend");
}

#[test]
fn who_doesnt_use_the_force_has_no_powers_to_show() {
    let mut play = Play::with_rules(Game::K1);
    let hero = play.hero();
    play.object(hero).creature_mut().expect("a creature").sheet.classes[0].powers = vec![PowerId(1)];
    let page = only(&play);
    assert_eq!((page.force_points, page.powers.len()), (None, 0));
    assert!(page.next_level.is_some() && !page.can_level_up);
    assert_eq!(page.possible_level, 3);
}

#[test]
fn the_player_of_k2_sees_what_the_story_may_teach_him() {
    let mut play = Play::with_rules(Game::K2);
    let (hero, friend) = (play.hero(), play.fighter("friend", 3.0));
    for action in [Action::AddAvailableNPCByObject, Action::AddPartyMember] {
        play.printed(friend, Code::new().object(0).int(6).call(action));
    }
    for id in [hero, friend] {
        play.object(id).creature_mut().expect("a creature").sheet = mystic();
    }
    let secrets = |play: &Play| {
        let people = &menu(play).people;
        [0, 1].map(|place| people[place].powers.iter().flatten().filter(|view| view.is_secret).count())
    };
    assert_eq!(secrets(&play), [1, 0]);
    play.object(hero).creature_mut().expect("a creature").sheet.classes[0].powers.push(PowerId(176));
    assert_eq!(secrets(&play), [0, 0]);
    assert!(only(&play).powers.iter().flatten().any(|view| view.power == 176));
}

#[test]
fn a_page_says_when_somebody_is_as_light_as_one_can_be() {
    let mut play = Play::with_rules(Game::K2);
    let hero = play.hero();
    let maker = play.object(hero).creature_mut().expect("a creature");
    (maker.membership.made_by_player, maker.sheet.alignment) = (true, Alignment::NEUTRAL);
    assert!(!only(&play).mastery);
    play.printed(hero, Code::new().int(50).int(2).object(0).call(Action::AdjustAlignment));
    assert_eq!((only(&play).alignment, only(&play).mastery), (100, true));
}

#[test]
fn at_home_there_are_pages_for_everybody_who_is_around() {
    let mut play = Play::with_rules(Game::K1);
    let hero = play.hero();
    play.uti("sword", SWORD, &[]);
    let friends = ["second", "first"].map(|tag| play.fighter(tag, 3.0));
    for (number, id) in [(6, friends[0]), (2, friends[1])] {
        let add = Code::new().object(0).int(number).call(Action::AddAvailableNPCByObject);
        play.printed(id, add);
        play.world.party.companions[number as usize].object = id;
    }
    let people = |play: &Play| -> Vec<(ObjectId, Option<u8>)> {
        menu(play).people.iter().map(|person| (person.object, person.companion)).collect()
    };
    assert_eq!((people(&play), menu(&play).is_home), (vec![(hero, None)], false));
    play.world.module.name = resref("ebo_m12aa");
    assert!(menu(&play).is_home);
    assert_eq!(people(&play), [(hero, None), (friends[1], Some(2)), (friends[0], Some(6))]);
    assert_eq!(menu(&play).people[1].name, Words::Own(String::new()), "they have no names here");
}
