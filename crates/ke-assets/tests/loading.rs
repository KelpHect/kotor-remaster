//! Loading by name: what an asset brings along, what is kept, dropped, swapped and replaced.

mod common;

use std::sync::Arc;

use common::{PLENTY, TestInstall, finish, model, tga};
use ke_assets::{AnyHandle, AssetKind, Assets, Clips, Handle, Layer, Layers, Model, Priority, Shape, State, Texture};
use ke_formats::ResRef;
use ke_jobs::Background;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// The first pixel of a loaded texture. Takes its data.
fn first_pixel(assets: &Assets, handle: Handle<Texture>) -> [u8; 3] {
    let data = assets.take_data(handle).expect("the texture is loaded and nobody took its data");
    [data[0], data[1], data[2]]
}

/// A model that needs `above` for its clips and only the texture `wall`, and the files of both.
fn small_scene(name: &str) -> TestInstall {
    let same = ["tar_wall01", "m01aa_01a_lm0", "fx_spark", "lens_flare1"].map(|texture| (texture, "wall"));
    let [mdl, mdx] =
        model(&[&same[..], &[("s_female02", "above"), ("v_chunk", "null"), ("plc_bench", "null")]].concat());
    let [above_mdl, above_mdx] = model(&[&same[..], &[("s_female02", "null")]].concat());
    let files = [
        ("hero.mdl", mdl),
        ("hero.mdx", mdx),
        ("above.mdl", above_mdl),
        ("above.mdx", above_mdx),
        ("wall.tga", tga(4, RED)),
        ("wall.txi", b"envmaptexture shine".to_vec()),
        ("shine.tga", tga(2, BLUE)),
    ];
    TestInstall::new(name, &files)
}

#[test]
fn a_model_brings_what_it_needs() {
    let install = small_scene("needs");
    let assets = install.assets();
    let hero = assets.handle::<Model>("Hero");
    assert_eq!((hero, &*assets.name(hero)), (assets.handle("hero"), "hero"), "names have no case");
    assert_eq!(assets.get(hero), State::Waiting);
    assert!(!assets.is_complete(hero));

    let hold = assets.hold(hero, Priority::Now);
    finish(&assets);
    let State::Ready(model) = hold.get() else { panic!("{:?}", assets.problems()) };
    assert_eq!((model.nodes.len(), model.meshes.len(), model.supermodel), (13, 4, ResRef::new("above")));
    assert!(assets.is_complete(hero));
    assert!(matches!(assets.get(assets.handle::<Texture>("shine")), State::Ready(_)), "through the TXI file of wall");
    let State::Ready(clips) = assets.get(assets.handle::<Clips>("above")) else { panic!("the supermodel's clips") };
    assert!(clips.find("WALK").is_some_and(|walk| walk.length == 1.5));
    assert_eq!(assets.get(assets.handle::<Model>("above")), State::Waiting, "only its clips are needed");
    assert_eq!(assets.get(assets.handle::<Shape>("hero")), State::Waiting, "nobody asked for it");
    assert_eq!((assets.problems(), assets.usage().loaded), (vec![], 5));
}

#[test]
fn what_nobody_holds_goes_when_memory_is_short() {
    let install = small_scene("budget");
    let assets = install.assets();
    let [hero, wall] = [assets.handle::<Model>("hero").into_any(), assets.handle::<Texture>("wall").into_any()];
    let hold = assets.hold(assets.handle::<Model>("hero"), Priority::Now);
    finish(&assets);
    let mut seen = 0;
    assert!(assets.changes(&mut seen).contains(&wall));
    assert_eq!(assets.changes(&mut seen), []);

    assets.set_budget(0);
    let usage = assets.usage();
    assert_eq!((usage.loaded, usage.bytes), (5, usage.held_bytes), "what is held stays, whatever the budget");
    drop(hold);
    assert_eq!((assets.usage().loaded, assets.usage().bytes), (0, 0));
    let dropped = assets.changes(&mut seen);
    assert!(dropped.len() == 5 && dropped.contains(&hero) && dropped.contains(&wall));

    assets.set_budget(PLENTY);
    let texture = assets.handle::<Texture>("wall");
    drop(assets.hold(texture, Priority::Now));
    assets.ask(assets.handle::<Texture>("shine"), Priority::Ahead);
    finish(&assets);
    assert_eq!(assets.get(texture), State::Waiting, "dropped before it was loaded, so it wasn't");
    assert!(matches!(assets.get(assets.handle::<Texture>("shine")), State::Ready(_)), "asked for, and there is room");
}

#[test]
fn two_holders_share_one_asset() {
    let install = small_scene("shared");
    let assets = install.assets();
    let wall = assets.handle::<Texture>("wall");
    let (first, second) = (assets.hold(wall, Priority::Soon), assets.hold(wall, Priority::Now));
    finish(&assets);
    let (State::Ready(one), State::Ready(other)) = (first.get(), second.get()) else { panic!("loaded") };
    assert!(Arc::ptr_eq(&one, &other));
    assets.set_budget(0);
    drop(first);
    assert!(matches!(second.get(), State::Ready(_)));
    assert!(assets.take_data(wall).is_some() && assets.take_data(wall).is_none(), "the data goes to one of them");
}

#[test]
fn a_changed_file_is_swapped_in_place() {
    let install = small_scene("swap");
    let assets = install.assets();
    let wall = assets.handle::<Texture>("wall");
    let hold = assets.hold(assets.handle::<Model>("hero"), Priority::Now);
    finish(&assets);
    assert_eq!(first_pixel(&assets, wall), RED);
    assert_eq!(assets.origin(wall).map(|origin| origin.layer), Some(Layer::Game));

    install.write("Override/wall.tga", &tga(8, BLUE));
    assets.refresh().expect("the folders can be listed");
    assert!(matches!(assets.get(wall), State::Ready(_)), "the old one is shown until the new one is there");
    finish(&assets);
    let State::Ready(texture) = assets.get(wall) else { panic!("loaded again") };
    assert_eq!((texture.width, first_pixel(&assets, wall)), (8, BLUE));
    let origin = assets.origin(wall).expect("loaded");
    assert_eq!((origin.layer, origin.places), (Layer::Mods, vec!["Override/wall.tga".into(), "data/base.bif".into()]));
    assert!(matches!(hold.get(), State::Ready(_)));

    // Half a file, as when a program is still writing it.
    install.write("Override/wall.tga", &tga(8, BLUE)[..30]);
    assets.refresh().expect("the folders can be listed");
    finish(&assets);
    assert!(matches!(assets.get(wall), State::Ready(texture) if texture.width == 8), "the last good one stays");
    assert_eq!(assets.problems().len(), 1);
    install.write("Override/wall.tga", &tga(16, RED));
    assets.refresh().expect("the folders can be listed");
    finish(&assets);
    assert!(matches!(assets.get(wall), State::Ready(texture) if texture.width == 16));
    assert_eq!(assets.problems(), []);
}

#[test]
fn a_missing_asset_is_replaced_and_reported_once() {
    let [mdl, mdx] = model(&[("s_female02", "null"), ("lens_flare1", "null"), ("v_chunk", "null")]);
    let damaged = mdl[..200].to_vec();
    let files = [("hero.mdl", mdl), ("hero.mdx", mdx.clone()), ("half.mdl", damaged), ("half.mdx", mdx)];
    let install = TestInstall::new("missing", &files);
    let assets = install.assets();
    let hold = assets.hold(assets.handle::<Model>("hero"), Priority::Now);
    let half = assets.hold(assets.handle::<Model>("half"), Priority::Now);
    finish(&assets);
    assert!(matches!(hold.get(), State::Ready(_)));
    let State::StandIn(texture) = assets.get(assets.handle::<Texture>("tar_wall01")) else { panic!("there is none") };
    assert_eq!((texture.width, texture.levels.len()), (64, 7));
    let State::StandIn(cube) = half.get() else { panic!("the model is cut off") };
    assert_eq!((cube.meshes.len(), cube.bounds.max.z), (1, 0.5));

    let problems = assets.problems();
    let names: Vec<_> = problems.iter().map(|problem| (problem.kind, &*problem.name)).collect();
    use AssetKind::{Model as M, Texture as T};
    assert_eq!(names, [(T, "fx_spark"), (T, "m01aa_01a_lm0"), (T, "tar_wall01"), (M, "half"), (M, "plc_bench")]);
    assert_eq!(problems[2].text, "there is no tar_wall01.tpc and tar_wall01.tga");
    assert_eq!(problems[2].needed_by, ["hero".into()]);
    assert!(problems[3].text.starts_with("data/base.bif: MDL, byte"), "{}", problems[3].text);

    install.write("Override/tar_wall01.tga", &tga(2, RED));
    assets.refresh().expect("the folders can be listed");
    finish(&assets);
    assert!(matches!(assets.get(assets.handle::<Texture>("tar_wall01")), State::Ready(_)));
    assert_eq!(assets.problems().len(), 4);
}

#[test]
fn another_module_brings_its_own_files() {
    let install = small_scene("module");
    install.write("Override/lamp.tga", &tga(2, BLUE));
    let assets = install.assets();
    let [held, unheld] = ["wall", "lamp"].map(|name| assets.handle::<Texture>(name));
    let hold = assets.hold(held, Priority::Now);
    assets.ask(unheld, Priority::Now);
    finish(&assets);

    let next = install.layers().with_folder(Layer::Remaster, install.path("ours")).expect("no such folder yet");
    install.write("ours/a/lamp.tga", &tga(4, RED));
    install.write("ours/WALL.TGA", &tga(16, RED));
    assets.mount(next.reread().expect("the folders can be listed"));
    assert_eq!(assets.get(unheld), State::Waiting, "it may be another one now");
    finish(&assets);
    assert!(matches!(hold.get(), State::Ready(texture) if texture.width == 16));
    let hold = assets.hold(unheld, Priority::Now);
    finish(&assets);
    assert!(matches!(hold.get(), State::Ready(texture) if texture.width == 4));
    assert_eq!(
        assets.origin(unheld).map(|origin| (origin.layer, origin.places)),
        Some((Layer::Remaster, vec!["a/lamp.tga".to_owned()]))
    );
}

#[test]
fn the_urgent_goes_first() {
    let files: Vec<(String, Vec<u8>)> = (0..40).map(|i| (format!("t{i}.tga"), tga(64, [i, i, i]))).collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.clone())).collect();
    let install = TestInstall::new("urgent", &files);
    let background = Background::new(1).expect("a thread starts");
    let assets = Assets::new(install.layers(), &background, PLENTY);
    let handles: Vec<Handle<Texture>> = (0..40).map(|i| assets.handle(&format!("t{i}"))).collect();
    let _ahead: Vec<_> = handles.iter().map(|handle| assets.hold(*handle, Priority::Ahead)).collect();
    let _now = assets.hold(handles[39], Priority::Now);
    finish(&assets);
    let order = assets.changes(&mut 0);
    let place = order.iter().position(|handle| *handle == AnyHandle::Texture(handles[39]));
    // The thread may have started with the others before the urgent one was asked for.
    assert!(place.is_some_and(|place| place < 20), "{place:?}");
}

#[test]
fn the_last_owner_may_go_while_threads_load() {
    let install = small_scene("owner");
    for _ in 0..5 {
        let assets = install.assets();
        let hold = assets.hold(assets.handle::<Model>("hero"), Priority::Now);
        drop(assets);
        drop(hold);
    }
}

#[test]
fn layers_are_searched_from_the_top() {
    let install = small_scene("layers");
    install.write("Override/wall.tga", &tga(4, RED));
    install.write("ours/wall.tga", &tga(4, RED));
    install.write("ours/deep/new_one.tga", &tga(4, RED));
    install.write("mine/wall.tga", &tga(4, RED));
    install.write("mine/wall.txi", b"decal 1");
    let game = install.layers();
    let all = game.clone().with_folder(Layer::Remaster, install.path("ours")).expect("listed");
    let all = all.with_folder(Layer::Settings, install.path("mine")).expect("listed");
    let places = |layers: &Layers, name| -> Vec<(Layer, String)> {
        let found = layers.find_all(name, ke_formats::ResType::TGA);
        found.iter().map(|found| (found.layer(), found.place().into_owned())).collect()
    };
    let place = |layer, place: &str| (layer, place.to_owned());
    let below = [place(Layer::Mods, "Override/wall.tga"), place(Layer::Game, "data/base.bif")];
    assert_eq!(places(&game, "wall"), below);
    assert_eq!(places(&all, "wall")[..2], [place(Layer::Settings, "wall.tga"), place(Layer::Remaster, "wall.tga")]);
    assert_eq!(places(&all, "wall")[2..], below);
    assert_eq!(places(&all, "new_one"), [place(Layer::Remaster, "deep/new_one.tga")]);
    assert!(all.names(ke_formats::ResType::TGA).contains("new_one"));

    let assets = Assets::new(all, &Background::new(1).expect("a thread starts"), PLENTY);
    let wall = assets.hold(assets.handle::<Texture>("wall"), Priority::Now);
    finish(&assets);
    let State::Ready(texture) = wall.get() else { panic!("{:?}", assets.problems()) };
    assert!(texture.settings.decal && texture.settings.environment.is_none(), "its own settings");
    let below = game.with_folder(Layer::Remaster, install.path("ours")).expect("listed");
    assets.mount(below);
    finish(&assets);
    let State::Ready(texture) = wall.get() else { panic!("{:?}", assets.problems()) };
    assert_eq!(texture.settings.environment, ResRef::new("shine"), "the settings of the texture it covers");
}
