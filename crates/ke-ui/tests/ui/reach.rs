//! Every page can be used without a mouse: with the arrow keys, and with a controller.

use std::collections::{BTreeMap, BTreeSet};

use ke_ui::{Direction, Input, PadButton, Role};

use crate::player::Player;
use crate::{front, k2, k2_menu, k2_places, menu, pazaak, places};

const SIZE: [u32; 2] = [1280, 960];
const SHIFT: u8 = 0x2A;
const TAB: u8 = 0x0F;
const ARROWS: [(Direction, u8); 4] =
    [(Direction::Up, 0xC8), (Direction::Down, 0xD0), (Direction::Left, 0xCB), (Direction::Right, 0xCD)];

/// Every page of a game, open and filled.
pub fn pages_of_k1() -> Vec<Player> {
    let mut pages = front::every_screen();
    pages.extend(menu::every_page());
    pages.extend(places::pages().into_iter().chain(pazaak::pages()).map(|(_, page)| page));
    pages
}

pub fn pages_of_k2() -> Vec<Player> {
    let mut pages = k2::every_screen();
    pages.extend(k2_menu::every_page(SIZE).into_iter().chain(k2_places::every_page(SIZE)).map(|(_, page)| page));
    pages
}

fn active(player: &Player) -> Option<String> {
    player.nodes().into_iter().find(|node| node.is_active && node.role != Role::Row).map(|node| node.tag)
}

/// The controls to which one key or button after the other leads.
fn around(player: &mut Player, inputs: &[Input]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    loop {
        player.act(inputs);
        match active(player) {
            Some(tag) if seen.insert(tag.clone()) => {}
            _ => return seen,
        }
    }
}

/// The controls to which the arrow keys lead. A list keeps them until its end.
fn by_arrows(player: &mut Player) -> BTreeSet<String> {
    let mut ways: BTreeMap<String, [Option<String>; 4]> = BTreeMap::new();
    let layout = player.screen();
    let Some(mut here) = active(player).or_else(|| {
        player.key(ARROWS[1].1);
        active(player)
    }) else {
        return BTreeSet::new();
    };
    let step = |player: &mut Player, from: &str, key: u8| {
        for _ in 0..200 {
            player.key(key);
            let there = active(player).unwrap_or_default();
            if there != from {
                return there;
            }
        }
        from.to_owned()
    };
    for _ in 0..2000 {
        if player.screen() != layout {
            break;
        }
        let known = ways.entry(here.clone()).or_default();
        if let Some(number) = known.iter().position(Option::is_none) {
            let there = step(player, &here, ARROWS[number].1);
            ways.get_mut(&here).expect("it was just there")[number] = Some(there.clone());
            here = there;
            continue;
        }
        // The nearest place from which not every way is known.
        let mut before: BTreeMap<String, (String, u8)> = BTreeMap::new();
        let mut open = vec![here.clone()];
        let mut target = None;
        while let Some(place) = (!open.is_empty()).then(|| open.remove(0)) {
            if ways.get(&place).is_none_or(|known| known.iter().any(Option::is_none)) {
                target = Some(place);
                break;
            }
            for (next, (_, key)) in ways[&place].clone().into_iter().flatten().zip(ARROWS) {
                if next != here && !before.contains_key(&next) {
                    before.insert(next.clone(), (place.clone(), key));
                    open.push(next);
                }
            }
        }
        let Some(mut place) = target else { break };
        let mut keys = Vec::new();
        while place != here {
            let (from, key) = before[&place].clone();
            keys.push(key);
            place = from;
        }
        for key in keys.into_iter().rev() {
            here = step(player, &here, key);
        }
    }
    ways.into_keys().collect()
}

/// Pages on which the arrow keys do something of their own, as in the original, or have small buttons beside one that does the
/// same. Tab and the triggers lead to everything there.
const NOT_BY_ARROWS: [&str; 15] = [
    "abilities",
    "container",
    "galaxymap",
    "inventory",
    "journal",
    "messages",
    "optautopause",
    "optgameplay",
    "optgraphicsadv",
    "partyselection",
    "pazaakwager",
    "saveload",
    "titlemovie",
    "upgradeitems",
    "chargen",
];

/// Everything that a click acts on and to which the keys or the controller don't lead.
fn out_of_reach(pages: Vec<Player>) -> Vec<String> {
    let mut missing = Vec::new();
    for mut player in pages {
        let screen = player.screen();
        let backwards =
            [Input::KeyDown { key: SHIFT, is_repeat: false }, Input::KeyDown { key: TAB, is_repeat: false }];
        let keys = around(&mut player, &backwards);
        player.act(&[Input::KeyUp(SHIFT), Input::KeyUp(TAB)]);
        let pad = around(&mut player, &[Input::PadDown { button: PadButton::RightTrigger, is_repeat: false }]);
        let all: BTreeSet<String> = player
            .nodes()
            .into_iter()
            .filter(|node| !node.is_disabled && matches!(node.role, Role::Button | Role::Toggle | Role::Slider))
            .map(|node| node.tag)
            .collect();
        let mut check = |name: &str, seen: &BTreeSet<String>| {
            let lost: Vec<&str> = all.difference(seen).map(String::as_str).collect();
            if !lost.is_empty() {
                missing.push(format!("{screen}, {name}: {}", lost.join(" ")));
            }
        };
        check("keys", &keys);
        check("controller", &pad);
        if !NOT_BY_ARROWS.contains(&screen.as_str()) {
            check("arrows", &by_arrows(&mut player));
        }
    }
    missing
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_control_of_k1_is_in_reach_without_a_mouse() {
    let missing = out_of_reach(pages_of_k1());
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_control_of_k2_is_in_reach_without_a_mouse() {
    let missing = out_of_reach(pages_of_k2());
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// The buttons of a controller are explained only while somebody uses it.
fn check_hints(mut player: Player) {
    let press = |button| Input::PadDown { button, is_repeat: false };
    assert!(player.interface.explained_buttons().is_empty(), "nobody has touched a controller");
    for end in [Input::PadGone, Input::KeyDown { key: SHIFT, is_repeat: false }, Input::ButtonDown] {
        player.act(&[press(PadButton::RightTrigger)]);
        let explained: Vec<PadButton> =
            player.interface.explained_buttons().iter().map(|(button, _)| *button).collect();
        assert!(explained.contains(&PadButton::A) && explained.contains(&PadButton::B), "{explained:?}");
        player.act(&[end]);
        assert!(player.interface.explained_buttons().is_empty(), "after {end:?}");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_explains_the_buttons_of_a_controller_in_use() {
    check_hints(menu::every_page().swap_remove(1));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_explains_the_buttons_of_a_controller_in_use() {
    check_hints(k2_menu::every_page(SIZE).swap_remove(1).1);
}
