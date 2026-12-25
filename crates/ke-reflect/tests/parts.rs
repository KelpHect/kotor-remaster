//! Reading and changing parts of a value by their path, comparing two values, and taking changes back.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ke_math::Vec3;
use ke_reflect::json::Json;
use ke_reflect::{Change, PartError, Reflect, Value, compare, read_part, remove_part, write_part};

#[derive(Clone, Debug, PartialEq, Reflect)]
struct World {
    objects: BTreeMap<Id, Object>,
    names: BTreeMap<String, u8>,
    links: BTreeMap<(u8, u8), bool>,
    party: BTreeSet<Id>,
    best: Option<f32>,
    #[reflect(rebuilt)]
    changes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Id(u32);

#[derive(Clone, Debug, PartialEq, Reflect)]
struct Object {
    place: Vec3,
    leader: Option<Id>,
    kind: Kind,
    #[reflect(rebuilt)]
    model: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Reflect)]
enum Kind {
    Waypoint,
    Creature(Box<Creature>),
    Door {
        #[reflect(unit = "points", range = 0..=100)]
        hardness: u8,
        key: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Reflect)]
struct Creature {
    #[reflect(range = ..=999)]
    hit_points: i32,
    effects: Vec<(Id, f32)>,
    #[reflect(default)]
    orders: VecDeque<u16>,
}

fn world() -> World {
    let creature = Creature { hit_points: 10, effects: vec![(Id(1), 0.5), (Id(2), 1.5)], orders: VecDeque::new() };
    let object = |kind| Object { place: Vec3::new(1.0, 2.0, 3.0), leader: None, kind, model: Some("loaded") };
    World {
        objects: BTreeMap::from([
            (Id(4), object(Kind::Waypoint)),
            (Id(17), object(Kind::Creature(Box::new(creature)))),
            (Id(300), object(Kind::Door { hardness: 7, key: None })),
        ]),
        names: BTreeMap::from([("a.b [c]".to_owned(), 1), ("plain".to_owned(), 2)]),
        links: BTreeMap::from([((1, 2), true)]),
        party: BTreeSet::from([Id(1), Id(17)]),
        best: Some(1.5),
        changes: 9,
    }
}

#[test]
fn a_path_leads_to_a_part() {
    let read = |path: &str| read_part(&world(), path).expect(path).to_string();
    assert_eq!(read("objects[17].kind.Creature.hit_points"), "10");
    assert_eq!(read("objects[17].kind.Creature.effects[1]"), "[2, 1.5]");
    assert_eq!(read("objects[17].kind.Creature.effects[1][1]"), "1.5");
    assert_eq!(read("objects[300].kind.Door.key"), "null");
    assert_eq!(read("objects[300].place[2]"), "3.0");
    assert_eq!(read("objects[4].kind"), "\"Waypoint\"");
    assert_eq!(read("names[plain]"), "2");
    assert_eq!(read("names[\"a.b [c]\"]"), "1");
    assert_eq!(read("links[[1, 2]]"), "true");
    assert_eq!(read("party[17]"), "17");
    assert_eq!(read_part(&5_u8, ""), Ok(Value::of(&5_u8)), "an empty path is the whole value");
}

#[test]
fn a_value_lists_its_parts() {
    let parts = |path: &str| {
        let part = read_part(&world(), path).expect(path);
        part.parts(path).into_iter().map(|(path, value)| format!("{path} {value}")).collect::<Vec<_>>()
    };
    let names: Vec<String> = Value::of(&world()).parts("").into_iter().map(|(path, _)| path).collect();
    assert_eq!(names, ["objects", "names", "links", "party", "best"]);
    assert_eq!(parts("names"), ["names[\"a.b [c]\"] 1", "names[plain] 2"]);
    assert_eq!(parts("objects[300].kind"), ["objects[300].kind.Door.hardness 7", "objects[300].kind.Door.key null"]);
    assert_eq!(parts("objects[17].kind")[0].split_once(' ').expect("a value").0, "objects[17].kind.Creature");
    let first = "objects[17].kind.Creature.effects[0]";
    assert_eq!(parts(first), [format!("{first}[0] 1"), format!("{first}[1] 0.5")]);
    assert_eq!(parts("party"), ["party[1] 1", "party[17] 17"]);
    assert_eq!(parts("links"), ["links[\"[1, 2]\"] true"]);
    for path in ["objects[4].leader", "objects[4].kind", "objects[17].kind.Creature.hit_points"] {
        assert_eq!(parts(path), [""; 0], "{path}");
    }
}

#[test]
fn a_wrong_path_says_what_there_is() {
    let refused = |path: &str| read_part(&world(), path).expect_err(path).to_string();
    assert_eq!(refused("object"), "there is no `object`; there are objects, names, links, party, best");
    assert_eq!(refused("objects[5].place"), "objects: there is no [5] among the 3 entries");
    assert_eq!(refused("objects[x]"), "objects: line 1: a whole number expected, the text `x` found");
    assert_eq!(refused("objects[4].kind.Door"), "objects[4].kind: the variant here is `Waypoint`, not `Door`");
    assert_eq!(
        refused("objects[300].kind.Door"),
        "objects[300].kind.Door: the next step is a field; there are hardness, key"
    );
    assert_eq!(refused("objects[300].kind.Door.key[0]"), "objects[300].kind.Door.key: there is nothing here (null)");
    assert_eq!(
        refused("objects[17].kind.Creature.effects[2]"),
        "objects[17].kind.Creature.effects: there is no [2]; the list has 2 items, counted from 0"
    );
    assert_eq!(
        refused("objects[17].kind.Creature.hit_points.x"),
        "objects[17].kind.Creature.hit_points: this value has no parts, so `x` leads nowhere"
    );
    assert_eq!(refused("objects[17"), "objects: a `]` is missing");
    assert_eq!(refused("objects."), "objects: a name is missing after the `.`");
    assert_eq!(refused("names[plain]x"), "names[plain]: `.` or `[` expected");
}

#[test]
fn a_part_gets_a_new_value_and_the_old_one_back() {
    let mut value = world();
    let mut write = |path: &str, json: &str| write_part(&mut value, path, &Json::parse(json).expect("valid JSON"));
    let changes = [
        write("objects[17].kind.Creature.hit_points", "-5"),
        write("objects[17].kind.Creature.effects", "[[9, 2]]"),
        write("objects[4].leader", "17"),
        write("objects[4].place", "[0, 0, 0.1]"),
        write("objects[300].kind", "\"Waypoint\""),
        write("names[\"a.b [c]\"]", "200"),
    ]
    .map(|change| change.expect("allowed"));

    let mut expected = world();
    let creature = Creature { hit_points: -5, effects: vec![(Id(9), 2.0)], orders: VecDeque::new() };
    expected.objects.get_mut(&Id(17)).expect("it is there").kind = Kind::Creature(Box::new(creature));
    let object = expected.objects.get_mut(&Id(4)).expect("it is there");
    (object.leader, object.place) = (Some(Id(17)), Vec3::new(0.0, 0.0, 0.1));
    expected.objects.get_mut(&Id(300)).expect("it is there").kind = Kind::Waypoint;
    expected.names.insert("a.b [c]".to_owned(), 200);
    assert_eq!(value, expected, "what is rebuilt on loading is still there, because only parts were replaced");

    for change in changes.iter().rev() {
        change.clone().reversed().apply(&mut value).expect("the part is still there");
    }
    assert_eq!(value, world());
    for change in &changes {
        change.apply(&mut value).expect("the part is still there");
    }
    assert_eq!(value, expected);
}

#[test]
fn items_and_entries_come_and_go() {
    let mut value = world();
    let json = |text| Json::parse(text).expect("valid JSON");
    let mut changes = vec![
        write_part(&mut value, "objects[17].kind.Creature.effects[2]", &json("[3, 9]")).expect("the end of a list"),
        remove_part(&mut value, "objects[17].kind.Creature.effects[0]").expect("the first item"),
        write_part(&mut value, "objects[17].kind.Creature.orders[0]", &json("7")).expect("an empty list"),
        write_part(&mut value, "names[new]", &json("5")).expect("a new key"),
        remove_part(&mut value, "names[plain]").expect("an old key"),
        write_part(&mut value, "party[4]", &json("4")).expect("a new member"),
        remove_part(&mut value, "party[17]").expect("an old member"),
        remove_part(&mut value, "links[[1,2]]").expect("a key made of two numbers"),
        remove_part(&mut value, "objects[4]").expect("an object"),
    ];
    let shown: Vec<String> = changes.iter().map(Change::to_string).collect();
    assert_eq!(shown[0], "objects[17].kind.Creature.effects[2]: added [3, 9.0]");
    assert_eq!(shown[4], "names[plain]: removed 2");

    let mut expected = world();
    let Kind::Creature(creature) = &mut expected.objects.get_mut(&Id(17)).expect("it is there").kind else {
        unreachable!()
    };
    (creature.effects, creature.orders) = (vec![(Id(2), 1.5), (Id(3), 9.0)], VecDeque::from([7]));
    expected.names = BTreeMap::from([("a.b [c]".to_owned(), 1), ("new".to_owned(), 5)]);
    expected.links.clear();
    expected.party = BTreeSet::from([Id(1), Id(4)]);
    expected.objects.remove(&Id(4));
    assert_eq!(value, expected);

    changes.reverse();
    for change in changes {
        change.reversed().apply(&mut value).expect("nothing else has changed");
    }
    let mut before = world();
    before.objects.get_mut(&Id(4)).expect("it is there").model = None;
    assert_eq!(value, before, "the object that came back has lost what only lives in memory");
}

#[test]
fn what_cannot_be_added_or_removed_stays() {
    let mut value = world();
    let json = Json::parse("1").expect("valid JSON");
    let refused = |result: Result<Change, PartError>| result.expect_err("it can't be done").to_string();
    assert_eq!(
        refused(write_part(&mut value, "objects[17].kind.Creature.effects[3]", &json)),
        "objects[17].kind.Creature.effects: there is no [3]; the list has 2 items, counted from 0"
    );
    assert_eq!(
        refused(remove_part(&mut value, "objects[17].place[0]")),
        "objects[17].place[0]: only an item of a list or an entry of a map can be removed"
    );
    assert_eq!(
        refused(remove_part(&mut value, "names")),
        "names: only an item of a list or an entry of a map can be removed"
    );
    assert_eq!(refused(remove_part(&mut value, "names[x]")), "names: there is no [x] among the 2 entries");
    assert_eq!(
        refused(write_part(&mut value, "party[2]", &json)),
        "party[2]: the member of a set is its own key; add and remove members instead"
    );
    assert_eq!(value, world());
}

#[test]
fn a_value_that_is_not_allowed_changes_nothing() {
    let mut value = world();
    let mut refused = |path: &str, json: &str| {
        let error = write_part(&mut value, path, &Json::parse(json).expect("valid JSON")).expect_err(path);
        assert!(matches!(error, PartError::Refused(_)), "{error}");
        error.to_string()
    };
    assert_eq!(
        refused("objects[300].kind.Door.hardness", "101"),
        "line 1: 101 isn't allowed; allowed are whole numbers, 0 to 100 points"
    );
    assert_eq!(
        refused("objects[17].kind.Creature.hit_points", "1000"),
        "line 1: 1000 isn't allowed; allowed are whole numbers, -2147483648 to 999"
    );
    assert_eq!(
        refused(
            "objects[300]",
            r#"{"place": [0, 0, 0], "leader": null, "kind": {"Door": {"hardness": 200, "key": null}}}"#
        ),
        "line 1: kind.Door.hardness: 200 isn't allowed; allowed are whole numbers, 0 to 100 points"
    );
    assert_eq!(value, world());
}

#[test]
fn a_comparison_gives_the_changes_from_one_value_to_the_other() {
    let before = world();
    let mut after = world();
    after.changes = 0;
    assert_eq!(compare(&before, &after), [], "what is rebuilt doesn't count");

    let Kind::Creature(creature) = &mut after.objects.get_mut(&Id(17)).expect("it is there").kind else {
        unreachable!()
    };
    (creature.effects[0].1, creature.orders) = (0.25, VecDeque::from([4, 5]));
    let object = after.objects.get_mut(&Id(300)).expect("it is there");
    (object.leader, object.kind) = (Some(Id(17)), Kind::Waypoint);
    after.objects.remove(&Id(4));
    after.names = BTreeMap::from([("a.b [c]".to_owned(), 3), ("x".to_owned(), 4)]);
    after.party = BTreeSet::from([Id(2), Id(17)]);
    after.links.insert((1, 2), false);
    after.best = Some(0.5);
    let changes = compare(&before, &after);
    let expected = r#"
objects[4]: removed {"place": [1.0, 2.0, 3.0], "leader": null, "kind": "Waypoint"}
objects[17].kind.Creature.effects[0][1]: 0.5 -> 0.25
objects[17].kind.Creature.orders[0]: added 4
objects[17].kind.Creature.orders[1]: added 5
objects[300].leader: null -> 17
objects[300].kind: {"Door": {"hardness": 7, "key": null}} -> "Waypoint"
names["a.b [c]"]: 1 -> 3
names[plain]: removed 2
names[x]: added 4
links["[1, 2]"]: true -> false
party[1]: removed 1
party[2]: added 2
best: 1.5 -> 0.5"#;
    assert_eq!(changes.iter().map(|change| format!("\n{change}")).collect::<String>(), expected);

    let mut value = world();
    changes.iter().for_each(|change| change.apply(&mut value).expect("it fits the value it was made for"));
    assert_eq!(compare(&value, &after), []);
    let back = compare(&after, &before);
    assert!(back.iter().any(|change| change.to_string() == "objects[17].kind.Creature.orders[1]: removed 5"));
    back.iter().for_each(|change| change.apply(&mut value).expect("the last item of a list goes first"));
    assert_eq!(compare(&value, &before), []);
}

#[test]
fn bytes_change_together() {
    let (before, after) = (Vec::from([1_u8, 2, 3]), Vec::from([1_u8, 9]));
    let changes = compare(&before, &after);
    assert_eq!(changes.iter().map(Change::to_string).collect::<Vec<_>>(), [": [1, 2, 3] -> [1, 9]"]);
    assert_eq!(compare(&vec![1_u16, 2, 3], &vec![1_u16, 9]).len(), 2, "other lists change item by item");
}
