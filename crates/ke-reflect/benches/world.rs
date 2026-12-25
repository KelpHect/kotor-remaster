//! How long a world of the size of a busy area takes to store, hash, read and compare, and how big it is.
//!
//! `cargo bench -p ke-reflect`

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ke_math::Vec3;
use ke_reflect::{Encoder, Reflect, binary, compare, hash, json};

#[derive(Clone, Reflect)]
struct World {
    objects: BTreeMap<Id, Object>,
    variables: BTreeMap<String, i32>,
    random: [u64; 4],
    clock: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Id(u32);

#[derive(Clone, Reflect)]
struct Object {
    tag: Arc<str>,
    template: Arc<str>,
    name: Option<String>,
    place: Vec3,
    facing: f32,
    faction: u16,
    scripts: [Arc<str>; 13],
    flags: [bool; 6],
    numbers: [u8; 8],
    kind: Kind,
}

#[derive(Clone, Reflect)]
enum Kind {
    Creature(Box<Creature>),
    Door { state: u8, lock: u8, hit_points: i16, linked_to: Arc<str> },
    Placeable { state: u8, appearance: u16, hit_points: i16, items: Vec<Id> },
    Item { base: u16, stack: u16, charges: u8, properties: Vec<(u16, u16, u16)>, owner: Id },
    Trigger { corners: Vec<Vec3>, inside: BTreeSet<Id> },
}

#[derive(Clone, Reflect)]
struct Creature {
    hit_points: i16,
    force_points: i16,
    experience: u32,
    alignment: u8,
    abilities: [u8; 6],
    skills: [u8; 8],
    classes: Vec<(u8, u8)>,
    feats: BTreeSet<u16>,
    powers: BTreeSet<u16>,
    equipment: BTreeMap<u8, Id>,
    items: Vec<Id>,
    effects: Vec<Effect>,
    actions: VecDeque<Action>,
    seen: BTreeMap<Id, (bool, bool, f32)>,
    velocity: Vec3,
    target: Option<Id>,
}

#[derive(Clone, Reflect)]
enum Effect {
    Bonus { ability: u8, amount: i8, left: Option<f32>, creator: Id },
    Regeneration { amount: i16, interval: f32, left: f32 },
    Immunity(u16),
}

#[derive(Clone, Reflect)]
enum Action {
    Move { to: Vec3, run: bool, path: Vec<Vec3> },
    Attack(Id),
    Script { name: Arc<str>, position: u32, stack: Vec<i32>, due: f32 },
}

fn world(objects: u32) -> World {
    let names: Vec<Arc<str>> = (0..40).map(|number| format!("k_def_script{number:02}").into()).collect();
    let name = |number: u32| names[number as usize % names.len()].clone();
    let place = |number: u32| Vec3::new(number as f32 * 1.3, 40.0 - number as f32 * 0.7, 0.25);
    let creature = |id: u32| Creature {
        hit_points: 20 + (id % 50) as i16,
        force_points: 0,
        experience: id * 150,
        alignment: 50,
        abilities: [10, 12, 14, 8, 10, 16],
        skills: [0, 1, 2, 3, 0, 0, 5, 0],
        classes: vec![(3, 8)],
        feats: (0..15).map(|feat| (feat * 7 + id % 5) as u16).collect(),
        powers: (0..id % 6).map(|power| power as u16 * 11).collect(),
        equipment: (0..5).map(|slot| (slot as u8, Id(0x8000_0000 + id * 5 + slot))).collect(),
        items: (0..4).map(|item| Id(0x8000_1000 + id * 4 + item)).collect(),
        effects: vec![
            Effect::Bonus { ability: 2, amount: 4, left: Some(18.5), creator: Id(id) },
            Effect::Regeneration { amount: 1, interval: 6.0, left: 100.0 },
            Effect::Immunity(12),
        ],
        actions: VecDeque::from([
            Action::Move { to: place(id + 9), run: true, path: (0..6).map(|step| place(id + step)).collect() },
            Action::Attack(Id(id + 1)),
            Action::Script { name: name(id), position: 1300, stack: vec![1, -5, 300], due: 2.5 },
        ]),
        seen: (0..12).map(|other| (Id(id + other), (true, false, 12.5))).collect(),
        velocity: Vec3::new(1.0, 0.0, 0.0),
        target: Some(Id(id + 3)),
    };
    let object = |id: u32| Object {
        tag: format!("end_object{}", id % 70).into(),
        template: name(id * 3),
        name: id.is_multiple_of(4).then(|| format!("Republic Soldier {id}")),
        place: place(id),
        facing: id as f32 * 0.1,
        faction: (id % 5) as u16,
        scripts: std::array::from_fn(|slot| if slot % 3 == 0 { name(id + slot as u32) } else { "".into() }),
        flags: [false; 6],
        numbers: [0; 8],
        kind: match id % 10 {
            0..3 => Kind::Creature(Box::new(creature(id))),
            3 => Kind::Door { state: 1, lock: 28, hit_points: 60, linked_to: name(id) },
            4..6 => Kind::Placeable { state: 0, appearance: 210, hit_points: 15, items: vec![Id(id + 1), Id(id + 2)] },
            6..9 => Kind::Item { base: 41, stack: 1, charges: 0, properties: vec![(3, 5, 1); 3], owner: Id(id / 2) },
            _ => Kind::Trigger { corners: (0..5).map(place).collect(), inside: BTreeSet::from([Id(id)]) },
        },
    };
    World {
        objects: (0..objects).map(|id| (Id(id), object(id))).collect(),
        variables: (0..700).map(|number| (format!("END_VARIABLE_{number}"), number % 3)).collect(),
        random: [0x1234_5678_9abc_def0; 4],
        clock: 123_456,
    }
}

/// The shortest of many runs, which other programs disturb least.
fn time<T>(what: &str, mut run: impl FnMut() -> T) {
    let mut best = Duration::MAX;
    for _ in 0..500 {
        let start = Instant::now();
        black_box(run());
        best = best.min(start.elapsed());
    }
    println!("{what:<28}{:>8.1} us", best.as_secs_f64() * 1e6);
}

fn main() {
    let world = world(400);
    let bytes = binary::to_bytes(&world);
    println!(
        "{} objects, {} bytes, {} as a document, {} as JSON",
        world.objects.len(),
        bytes.len(),
        binary::to_document(&world).len(),
        json::to_line(&world).len()
    );
    let mut out = Encoder::new();
    time("encode and hash", || {
        out.clear();
        world.encode(&mut out);
        out.hash()
    });
    time("hash alone", || out.hash());
    time("hash with new memory", || hash(&world));
    time("decode", || binary::from_bytes::<World>(&bytes));
    time("clone", || world.clone());
    let document = binary::to_document(&world);
    time("write a document", || binary::to_document(&world));
    time("read a document", || binary::from_document::<World>(&document));
    let mut other = world.clone();
    other.clock += 1;
    time("compare", || compare(&world, &other));
    time("JSON", || json::to_line(&world));
    let text = json::to_text(&world);
    time("read JSON", || json::from_text::<World>(&text));
}
