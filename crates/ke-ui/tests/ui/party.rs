//! A made-up party in a made-up area: what it wears, has, knows and has done.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    AbilityView, ChoiceView, ClassView, CompanionView, FigureView, Fit, HandView, InterfaceView, ItemView, MapNoteView,
    MapView, MemberView, MenuView, NoticeView, NumberView, ObjectId, PersonView, PlaceView, PlayingView, PowerView,
    QuestList, QuestOrder, QuestView, SkillView, TalkView, Words,
};

pub const HERO: ObjectId = ObjectId::new(0x100);
pub const FRIEND: ObjectId = ObjectId::new(0x101);
pub const DROID: ObjectId = ObjectId::new(0x102);

/// What the hero wears.
pub const ROBE: ObjectId = ObjectId::new(0x200);
pub const SWORD: ObjectId = ObjectId::new(0x201);
pub const SHORT_SWORD: ObjectId = ObjectId::new(0x202);
/// What the party carries, in this order.
pub const BELT: ObjectId = ObjectId::new(0x210);
pub const SYRINGE: ObjectId = ObjectId::new(0x211);
pub const PLATE: ObjectId = ObjectId::new(0x212);
pub const NOTE: ObjectId = ObjectId::new(0x213);
pub const STAFF: ObjectId = ObjectId::new(0x214);
pub const RIFLE: ObjectId = ObjectId::new(0x215);
pub const OTHER_ROBE: ObjectId = ObjectId::new(0x216);
/// What he has in his other set of weapons in K2.
pub const PISTOL: ObjectId = ObjectId::new(0x203);

fn own(text: &str) -> Words {
    Words::Own(text.into())
}

pub fn item(object: ObjectId, name: &str, icon: &str, base: u16) -> ItemView {
    let description =
        own(&format!("{name}. It has a story that somebody wrote down for it, in more words than one line has."));
    ItemView { object, name: own(name), description, icon: icon.into(), base, count: 1, ..ItemView::default() }
}

fn wearable(object: ObjectId, name: &str, icon: &str, base: u16) -> ItemView {
    ItemView { is_wearable: true, ..item(object, name, icon, base) }
}

fn number(value: i32, change: i32) -> NumberView {
    NumberView { value, change }
}

/// A place with something in it, or with nothing.
fn place(slot: u8, worn: Option<ItemView>, choices: &[(ObjectId, Fit)]) -> PlaceView {
    let choices = choices.iter().map(|(item, fit)| ChoiceView { item: *item, fit: *fit }).collect();
    PlaceView { slot, worn, choices, ..PlaceView::default() }
}

fn figure() -> Option<FigureView> {
    Some(FigureView { model: ResRef::new("pmbam").expect("a name"), texture: None, attachments: Vec::new() })
}

fn power(power: u16, cost: i32, surcharge: i32) -> PowerView {
    PowerView { power, cost, surcharge, is_secret: false }
}

fn person(object: ObjectId, name: &str, portrait: &str) -> PersonView {
    PersonView {
        object,
        tag: name.to_lowercase(),
        name: own(name),
        portrait: portrait.into(),
        classes: vec![ClassView { class: 0, level: 7 }],
        experience: 21000,
        next_level: Some(28000),
        alignment: 65,
        hit_points: number(74, 0),
        max_hit_points: 74,
        defence: number(16, 0),
        abilities: [14, 15, 12, 10, 8, 13]
            .map(|score| AbilityView { score: number(score, 0), modifier: number((score - 10).div_euclid(2), 0) }),
        saves: [6, 7, 2].map(|save| number(save, 0)),
        skills: (0..8).map(|skill| SkillView { rank: skill % 5, bonus: 1 }).collect(),
        feats: vec![vec![5, 6, 4], vec![8, 19, 81], vec![39], vec![43, 36], vec![44], vec![55, 1]],
        places: [0, 1, 3, 4, 5, 7, 8, 9, 10].map(|slot| place(slot, None, &[])).to_vec(),
        right_hand: HandView { damage: [1, 4], attack: 5, ..HandView::default() },
        figure: figure(),
        ..PersonView::default()
    }
}

/// A soldier who became a Jedi, with two weapons.
pub fn hero() -> PersonView {
    let mut hero = PersonView {
        classes: vec![ClassView { class: 0, level: 4 }, ClassView { class: 3, level: 3 }],
        hit_points: number(80, 8),
        max_hit_points: 72,
        force_points: Some(number(31, 0)),
        max_force_points: 40,
        defence: number(19, 3),
        // Speed, and slowness.
        effects: vec![2, 28],
        powers: vec![vec![power(10, 25, -5), power(28, 25, -5)], vec![power(43, 20, 4)], vec![power(23, 10, 0)]],
        right_hand: HandView { damage: [5, 15], is_damage_raised: true, attack: 9, is_attack_raised: true },
        left_hand: Some(HandView { damage: [2, 7], is_damage_raised: false, attack: 4, is_attack_raised: false }),
        ..person(HERO, "Kell Vorn", "po_pmhc4")
    };
    hero.abilities[0].score = number(18, 4);
    hero.abilities[0].modifier = number(4, 2);
    hero.abilities[4].score = number(6, -2);
    hero.abilities[4].modifier = number(-2, -1);
    hero.saves[2] = number(4, 2);
    hero.places = vec![
        place(0, None, &[]),
        place(1, Some(robe()), &[(OTHER_ROBE, Fit::Fits), (PLATE, Fit::Refused)]),
        place(3, None, &[]),
        place(4, Some(sword()), &[(STAFF, Fit::Fits), (RIFLE, Fit::Unpaired)]),
        place(5, Some(short_sword()), &[]),
        place(7, None, &[]),
        place(8, None, &[]),
        place(9, None, &[]),
        place(10, None, &[(BELT, Fit::Fits)]),
    ];
    hero
}

fn robe() -> ItemView {
    wearable(ROBE, "Robe of a pupil", "ia_jedirobe_001", 35)
}

fn sword() -> ItemView {
    wearable(SWORD, "Long sword", "iw_lngswrd_001", 2)
}

fn short_sword() -> ItemView {
    wearable(SHORT_SWORD, "Short sword", "iw_shortswrd_001", 4)
}

/// Everything that the party carries.
pub fn items() -> Vec<ItemView> {
    vec![
        ItemView { is_new: true, ..wearable(BELT, "Belt with a hook", "ii_belt_001", 47) },
        ItemView { count: 12, is_usable: true, ..item(SYRINGE, "Something in a syringe", "ii_adrnaline_001", 53) },
        wearable(PLATE, "Plate that weighs a lot", "ia_class9_001", 43),
        ItemView { is_plot: true, ..item(NOTE, "Note with a number on it", "ii_datapad_001", 52) },
        wearable(STAFF, "Staff", "iw_qtrstaff_001", 0),
        wearable(RIFLE, "Rifle", "iw_blstrrfl_001", 77),
        wearable(OTHER_ROBE, "Robe of a knight", "ia_kghtrobe_001", 36),
    ]
}

fn quest(tag: &str, name: &str, planet: Option<u8>, is_new: bool) -> QuestView {
    let text = own(&format!("{name}: somebody has said what to do next, and it is written here in a few more words."));
    QuestView { tag: tag.into(), name: own(name), text, planet, is_new }
}

fn companion(name: &str, portrait: &str, class: u8) -> Option<CompanionView> {
    Some(CompanionView {
        name: own(name),
        portrait: portrait.into(),
        class,
        level: 7,
        alignment: 80,
        is_selectable: true,
        is_member: false,
        figure: figure(),
        tag: name.to_lowercase(),
    })
}

/// Everybody who can come along, by their numbers.
pub fn companions() -> Vec<Option<CompanionView>> {
    let mut companions = vec![None; 9];
    companions[0] = companion("Bree", "po_pbastila", 5).map(|friend| CompanionView { is_member: true, ..friend });
    companions[2] = companion("Tarn", "po_pcarth", 0);
    companions[7] = companion("T9", "po_pt3m3", 7).map(|droid| CompanionView { is_member: true, ..droid });
    companions[8] = companion("Orr", "po_pzaalbar", 0).map(|other| CompanionView { is_selectable: false, ..other });
    companions
}

/// A map of which the left half has been seen.
pub fn map() -> MapView {
    let cells = [44, 25];
    let columns = cells[0] + 1;
    MapView {
        area: own("Somewhere below"),
        picture: Some("lbl_mapm13aa".into()),
        cells,
        seen: (0..columns * (cells[1] + 1)).map(|cell| cell % columns < 24).collect(),
        notes: [(0x302, [200, 210], "The way out"), (0x301, [150, 128], "A shop"), (0x300, [60, 60], "A door")]
            .map(|(object, place, text)| MapNoteView { object: ObjectId::new(object), place, text: own(text) })
            .to_vec(),
        members: vec![Some([120, 100]), Some([130, 112]), Some([104, 110])],
        heading: 30.0,
        turn: 0,
        is_jammed: false,
        choice_refusal: None,
        way_home: None,
        way_home_question: None,
    }
}

/// The party away from home.
pub fn menu() -> MenuView {
    let friend = PersonView {
        companion: Some(0),
        classes: vec![ClassView { class: 5, level: 7 }],
        force_points: Some(number(60, 0)),
        max_force_points: 60,
        ..person(FRIEND, "Bree", "po_pbastila")
    };
    let droid = PersonView {
        companion: Some(7),
        is_droid: true,
        classes: vec![ClassView { class: 7, level: 7 }],
        ..person(DROID, "T9", "po_pt3m3")
    };
    let talk = [
        ("Bree", "I don't like this."),
        (
            "Kell Vorn",
            "Neither do I. But nobody else is here, and somebody has \
        to look what is behind that door before it closes again.",
        ),
        ("", "The door closes."),
    ];
    let notices = [("Bree was hit for 4.", true), ("You have lost 25 credits.", false), ("Nobody heard you.", false)];
    MenuView {
        people: vec![hero(), friend, droid],
        is_home: false,
        hero: "Kell Vorn".into(),
        credits: 1250,
        items: items(),
        has_used_item: false,
        quests: QuestList {
            order: QuestOrder::Received,
            quests: vec![
                quest("door", "The closed door", Some(3), true),
                quest("shop", "Something for the shop", Some(3), false),
                quest("far", "Far away from everything", None, false),
            ],
        },
        ended_quests: QuestList {
            order: QuestOrder::Name,
            quests: vec![quest("first", "The first steps", Some(1), false)],
        },
        talk: talk.map(|(speaker, line)| TalkView { speaker: speaker.into(), line: line.into() }).to_vec(),
        notices: notices.map(|(text, is_warning)| NoticeView { text: text.into(), is_warning }).to_vec(),
        fights: Vec::new(),
        companions: companions(),
        choice: None,
        choice_refusal: None,
    }
}

/// The numbers of companions of K2 that the party knows, with a name and a face for each.
const KNOWN_IN_K2: [(u8, &str, &str); 6] = [
    (0, "Dav", "po_patton"),
    (4, "Isra", "po_phandm"),
    (6, "Mother", "po_pkreia"),
    (7, "Lin", "po_pmira"),
    (8, "T9", "po_pt3m4"),
    (11, "Teo", "po_pdisciple"),
];

/// The party as K2 has it: a master of the light side with a second pair of weapons and more classes, and two of twelve
/// companions beside him.
pub fn menu_of_k2() -> MenuView {
    let mut menu = menu();
    let [hero, friend, droid] = &mut menu.people[..] else { unreachable!("three people") };
    hero.portrait = "po_pmhh01".into();
    hero.classes = vec![ClassView { class: 3, level: 15 }, ClassView { class: 11, level: 2 }];
    (hero.alignment, hero.mastery) = (100, true);
    hero.powers.push(vec![PowerView { is_secret: true, ..power(176, 15, 0) }]);
    let pistol = wearable(PISTOL, "Pistol", "iw_blstrpstl_001", 14);
    hero.places.extend([place(18, Some(pistol), &[(STAFF, Fit::Fits)]), place(19, None, &[])]);
    (friend.name, friend.portrait) = (own("Dav"), "po_patton".into());
    friend.classes = vec![ClassView { class: 2, level: 12 }];
    (friend.force_points, friend.max_force_points) = (None, 0);
    (droid.companion, droid.portrait) = (Some(8), "po_pt3m4".into());
    let mut companions = vec![None; 12];
    for (number, name, portrait) in KNOWN_IN_K2 {
        let is_member = [0, 8].contains(&number);
        let known = companion(name, portrait, 2).map(|companion| CompanionView { is_member, ..companion });
        companions[usize::from(number)] = known;
    }
    companions[7] = companions[7].take().map(|other| CompanionView { is_selectable: false, ..other });
    let fights = [("Kell Vorn attacks somebody: hit.", true), ("Attack 19 = 12 + 7.", false)];
    let fights = fights.map(|(text, is_warning)| NoticeView { text: text.into(), is_warning }).to_vec();
    MenuView { companions, fights, ..menu }
}

/// Lets the hero put something of the party's on, or take off what is in a place.
pub fn wear(menu: &mut MenuView, slot: u8, item: Option<ObjectId>) {
    let new = item.and_then(|item| menu.items.iter().position(|other| other.object == item));
    let new = new.map(|new| menu.items.remove(new));
    let place = menu.people[0].places.iter_mut().find(|place| place.slot == slot).expect("a place");
    menu.items.extend(std::mem::replace(&mut place.worn, new));
}

/// What the running game shows of all this. The first three are the party.
pub fn game(menu: MenuView) -> InterfaceView {
    // The player has had all lessons.
    let playing = PlayingView { lessons: u128::MAX, ..PlayingView::default() };
    let member = |person: &PersonView| MemberView {
        object: person.object,
        name: person.name.clone(),
        portrait: ResRef::new(&person.portrait).expect("a name"),
        hit_points: person.hit_points.value,
        max_hit_points: person.max_hit_points,
        force_points: person.force_points.map_or(0, |points| points.value),
        max_force_points: person.max_force_points,
        ..MemberView::default()
    };
    let party = menu.people.iter().take(3).map(member).collect();
    InterfaceView { menu: Arc::new(menu), map: Some(map()), party, playing, ..InterfaceView::default() }
}
