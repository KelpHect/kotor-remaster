//! Reading and changing one part of a value by its path.

use std::collections::BTreeMap;

use ke_math::Vec3;
use ke_reflect::json::Json;
use ke_reflect::{PartError, Reflect, read_part, restore_part, write_part};

#[derive(Clone, Debug, PartialEq, Reflect)]
struct World {
    objects: BTreeMap<Id, Object>,
    names: BTreeMap<String, u8>,
    links: BTreeMap<(u8, u8), bool>,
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
}

fn world() -> World {
    let creature = Creature { hit_points: 10, effects: vec![(Id(1), 0.5), (Id(2), 1.5)] };
    let object = |kind| Object { place: Vec3::new(1.0, 2.0, 3.0), leader: None, kind, model: Some("loaded") };
    World {
        objects: BTreeMap::from([
            (Id(4), object(Kind::Waypoint)),
            (Id(17), object(Kind::Creature(Box::new(creature)))),
            (Id(300), object(Kind::Door { hardness: 7, key: None })),
        ]),
        names: BTreeMap::from([("a.b [c]".to_owned(), 1), ("plain".to_owned(), 2)]),
        links: BTreeMap::from([((1, 2), true)]),
        changes: 9,
    }
}

#[test]
fn a_path_leads_to_a_part() {
    let read = |path: &str| read_part(&world(), path).expect(path);
    assert_eq!(read("objects[17].kind.Creature.hit_points"), "10");
    assert_eq!(read("objects[17].kind.Creature.effects[1]"), "[2, 1.5]");
    assert_eq!(read("objects[17].kind.Creature.effects[1][1]"), "1.5");
    assert_eq!(read("objects[300].kind.Door.key"), "null");
    assert_eq!(read("objects[300].place[2]"), "3.0");
    assert_eq!(read("objects[4].kind"), "\"Waypoint\"");
    assert_eq!(read("names[plain]"), "2");
    assert_eq!(read("names[\"a.b [c]\"]"), "1");
    assert_eq!(read("links[[1, 2]]"), "true");
    assert_eq!(read_part(&5_u8, ""), Ok("5".to_owned()), "an empty path is the whole value");
}

#[test]
fn a_wrong_path_says_what_there_is() {
    let refused = |path: &str| read_part(&world(), path).expect_err(path).to_string();
    assert_eq!(refused("object"), "there is no `object`; there are objects, names, links");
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
    let creature = Creature { hit_points: -5, effects: vec![(Id(9), 2.0)] };
    expected.objects.get_mut(&Id(17)).expect("it is there").kind = Kind::Creature(Box::new(creature));
    let object = expected.objects.get_mut(&Id(4)).expect("it is there");
    (object.leader, object.place) = (Some(Id(17)), Vec3::new(0.0, 0.0, 0.1));
    expected.objects.get_mut(&Id(300)).expect("it is there").kind = Kind::Waypoint;
    expected.names.insert("a.b [c]".to_owned(), 200);
    assert_eq!(value, expected, "what is rebuilt on loading is still there, because only parts were replaced");

    for change in changes.iter().rev() {
        restore_part(&mut value, &change.path, &change.before).expect("the part is still there");
    }
    assert_eq!(value, world());
    for change in &changes {
        restore_part(&mut value, &change.path, &change.after).expect("the part is still there");
    }
    assert_eq!(value, expected);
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
