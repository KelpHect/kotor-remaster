//! What is converted once is there at the next start, bit for bit, and nothing that happens to its files does any harm.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use common::{BLUE, RED, TestInstall, finish, plain_model, small_scene, tga};
use ke_assets::{AssetKind, Assets, Hold, Layer, Model, Options, Priority, Rig, Shape, State, Texture, Usage};
use ke_jobs::Background;

/// Everything there is in the small scene.
struct Scene {
    model: Model,
    rig: Rig,
    shape: Shape,
    textures: Vec<Texture>,
    data: Vec<Vec<u8>>,
}

fn hold(assets: &Assets) -> (Hold<Model>, Hold<Shape>) {
    let holds = (assets.hold(assets.handle("hero"), Priority::Now), assets.hold(assets.handle("hero"), Priority::Now));
    finish(assets);
    holds
}

fn loaded<T: ke_assets::Asset + Clone>(assets: &Assets, name: &str) -> T {
    match assets.get(assets.handle::<T>(name)) {
        State::Ready(value) => (*value).clone(),
        _ => panic!("{name} isn't loaded: {:?}", assets.problems()),
    }
}

fn scene(assets: &Assets) -> Scene {
    let _held = hold(assets);
    let textures = ["wall", "shine"];
    let mut data = textures.map(|name| assets.take_data(assets.handle::<Texture>(name)).expect("loaded")).to_vec();
    data.push(assets.take_data(assets.handle::<Model>("hero")).expect("loaded"));
    Scene {
        model: loaded(assets, "hero"),
        rig: loaded(assets, "hero"),
        shape: loaded(assets, "hero"),
        textures: textures.map(|name| loaded(assets, name)).to_vec(),
        data,
    }
}

fn assert_same(one: &Scene, other: &Scene) {
    assert_eq!((&one.model, &one.rig, &one.shape), (&other.model, &other.rig, &other.shape));
    assert_eq!((&one.textures, &one.data), (&other.textures, &other.data));
}

/// How many assets were converted, and how many came from the store.
fn counts(assets: &Assets) -> (u32, u32) {
    let Usage { converted, from_store, .. } = assets.usage();
    (converted, from_store)
}

/// The model, its rig, that of the model above, its shape and two textures.
const ALL: u32 = 6;

#[test]
fn a_second_start_only_reads_and_gives_the_same_bytes() {
    let install = small_scene("second start");
    let without = scene(&install.assets());
    let first = install.stored_assets();
    assert_same(&scene(&first), &without);
    assert_eq!(counts(&first), (ALL, 0));
    drop(first);
    let second = install.stored_assets();
    assert_same(&scene(&second), &without);
    assert_eq!(counts(&second), (0, ALL));
}

#[test]
fn a_changed_file_converts_only_what_is_made_of_it() {
    let install = small_scene("touched");
    let assets = install.stored_assets();
    let _held = hold(&assets);
    let mut before = counts(&assets);
    let mut look_again = || {
        assets.refresh().expect("the folders can be listed");
        finish(&assets);
        assert_eq!(assets.problems(), []);
        let now = counts(&assets);
        let change = (now.0 - before.0, now.1 - before.1);
        before = now;
        change
    };
    assert_eq!(look_again(), (0, 0), "nothing has changed");
    install.write("Override/wall.tga", &tga(8, BLUE));
    assert_eq!(look_again(), (1, 0), "the picture");
    install.write("Override/wall.txi", b"decal 1");
    assert_eq!(look_again(), (1, 0), "its settings");
    install.write("Override/unknown.tga", &tga(8, BLUE));
    assert_eq!(look_again(), (0, 0), "nobody needs this one");
    // What lies behind the end of the model changes nothing but the file.
    let [mdl, mdx] = plain_model("wall", "null");
    install.write("Override/above.mdl", &[mdl, vec![0; 4]].concat());
    install.write("Override/above.mdx", &mdx);
    assert_eq!(look_again(), (1, 0), "only the rig of the model above is needed");

    for file in ["wall.tga", "wall.txi", "above.mdl", "above.mdx"] {
        fs::remove_file(install.path("Override").join(file)).expect("it was just written");
    }
    assert_eq!(look_again(), (0, 2), "the old ones are still in the store");
}

/// Does something to the files of a store, and checks that a start with it goes well. Says how much was converted again.
fn converted_after(install: &TestInstall, whole: &Scene, damage: impl FnOnce(&Path)) -> u32 {
    drop(scene(&install.stored_assets()));
    damage(&install.path("store"));
    let assets = install.stored_assets();
    assert_same(&scene(&assets), whole);
    let converted = counts(&assets).0;
    drop(assets);
    let assets = install.stored_assets();
    assert_same(&scene(&assets), whole);
    assert_eq!(counts(&assets).0, 0, "it is whole again");
    converted
}

#[test]
fn a_damaged_store_is_made_whole_again() {
    let install = small_scene("damaged");
    let whole = scene(&install.assets());
    let change = |file: &'static str, change: fn(&mut Vec<u8>)| {
        move |store: &Path| {
            let mut bytes = fs::read(store.join(file)).expect("the store has this file");
            change(&mut bytes);
            fs::write(store.join(file), bytes).expect("it can be written");
        }
    };
    assert_eq!(converted_after(&install, &whole, |_| ()), 0);
    let flip_all = |bytes: &mut Vec<u8>| bytes.iter_mut().for_each(|byte| *byte ^= 0x40);
    assert_eq!(converted_after(&install, &whole, change("0000.pack", flip_all)), ALL);
    assert!((1..ALL).contains(&converted_after(
        &install,
        &whole,
        change("0000.pack", |bytes| *bytes.last_mut().expect("not empty") ^= 1)
    )));
    assert_eq!(converted_after(&install, &whole, change("0000.pack", Vec::clear)), ALL);
    assert_eq!(converted_after(&install, &whole, change("index", Vec::clear)), ALL);
    assert_eq!(converted_after(&install, &whole, change("index", flip_all)), ALL);
    let half = |bytes: &mut Vec<u8>| bytes.truncate(bytes.len() / 2);
    assert!((1..=ALL).contains(&converted_after(&install, &whole, change("index", half))));
    let remove = |file: &'static str| move |store: &Path| fs::remove_file(store.join(file)).expect("there is one");
    assert_eq!(converted_after(&install, &whole, remove("index")), ALL);
    let last_pack = |store: &Path| {
        for file in fs::read_dir(store).expect("the store is a folder") {
            let path = file.expect("a file").path();
            if path.extension().is_some_and(|extension| extension == "pack") {
                fs::remove_file(path).expect("nobody uses it");
            }
        }
    };
    assert_eq!(converted_after(&install, &whole, last_pack), ALL);
}

#[test]
fn a_second_program_reads_the_store_but_does_not_write() {
    let install = small_scene("two programs");
    let first = install.stored_assets();
    let _held = hold(&first);
    let second = install.stored_assets();
    let whole = scene(&second);
    assert_eq!(counts(&second), (0, ALL), "what the first had stored when the second was started");
    install.write("Override/wall.tga", &tga(8, BLUE));
    second.refresh().expect("the folders can be listed");
    let _held = hold(&second);
    assert_eq!(counts(&second).0, 1);
    drop((first, second));
    fs::remove_file(install.path("Override/wall.tga")).expect("it was just written");
    let third = install.stored_assets();
    assert_same(&scene(&third), &whole);
    assert_eq!(counts(&third), (0, ALL));
    install.write("Override/wall.tga", &tga(8, BLUE));
    third.refresh().expect("the folders can be listed");
    let _held = hold(&third);
    assert_eq!(counts(&third).0, 1, "the second has kept it to itself");
}

#[test]
fn all_content_is_converted_while_nothing_else_is_to_be_done() {
    let install = small_scene("ahead");
    install.write("Override/unused.tga", &tga(4, RED));
    install.write("Override/broken.tga", b"half");
    let assets = install.stored_assets();
    assets.convert_all();
    let held = hold(&assets);
    assert!(assets.wait_for_conversion(Duration::from_secs(30)), "{assets:?}");
    let usage = assets.usage();
    // Three parts of two models and four textures, of which one is broken.
    assert_eq!((usage.converted, usage.to_convert), (9, 0));
    assert_eq!(assets.problems().iter().map(|problem| &*problem.name).collect::<Vec<_>>(), ["broken"]);
    assert_eq!(usage.loaded, ALL, "the rest isn't kept in memory");
    drop((held, assets));
    let assets = install.stored_assets();
    let unused = assets.hold(assets.handle::<Texture>("unused"), Priority::Now);
    finish(&assets);
    assert!(matches!(unused.get(), State::Ready(_)));
    assert_eq!(counts(&assets), (0, 1));
}

#[test]
fn what_is_needed_next_is_converted_with_all_that_it_needs() {
    let install = small_scene("next");
    install.write("Override/unused.tga", &tga(4, RED));
    // Only where the party goes there are these.
    install.write("beyond/shine.tga", &tga(8, RED));
    let assets = install.stored_assets();
    let beyond = install.layers().with_folder(Layer::Remaster, install.path("beyond")).expect("it was just written");
    assets.convert_next([(beyond.clone(), BTreeSet::from([(AssetKind::Model, "hero".into())]))]);
    assert!(assets.wait_for_conversion(Duration::from_secs(30)), "{assets:?}");
    let usage = assets.usage();
    assert_eq!((usage.converted, usage.to_convert, usage.loaded), (ALL, 0, 0), "nothing else, and none of it is kept");
    drop(assets);
    let assets = common::assets(beyond, Some(install.path("store")));
    let _held = hold(&assets);
    assert_eq!(counts(&assets), (0, ALL));
}

#[test]
fn nothing_is_converted_ahead_that_has_no_room() {
    let install = small_scene("no room");
    let options = Options { store: Some(install.path("store")), store_budget: 1, budget: common::PLENTY };
    let assets = Assets::new(install.layers(), &Background::new(2).expect("threads start"), &options);
    assets.convert_all();
    assert!(assets.wait_for_conversion(Duration::from_secs(30)), "{assets:?}");
    assert!(assets.usage().converted < 9, "it stops as soon as there is too much");
    let _held = hold(&assets);
    assert_eq!(assets.usage().loaded, ALL, "what somebody needs is still there");
}
