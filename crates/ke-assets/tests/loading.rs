//! Loading by name: what an asset brings along, what is kept, dropped, swapped and replaced.

mod common;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::{BLUE, RED, TestInstall, assets, finish, model, small_scene, tga, waiting_assets};
use ke_assets::{AssetKind, Assets, Handle, Layer, Layers, Model, Priority, Shape, State, Texture, TextureFormat};
use ke_formats::gltf::made_up::{Squares, png};
use ke_formats::{ResRef, ResType};

/// The first pixel of a loaded texture. Takes its data.
fn first_pixel(assets: &Assets, handle: Handle<Texture>) -> [u8; 3] {
    let data = assets.take_data(handle).expect("the texture is loaded and nobody took its data");
    [data[0], data[1], data[2]]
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
    assert_eq!((model.meshes.len(), model.casters.len()), (4, 1));
    assert!(assets.is_complete(hero));
    assert!(matches!(assets.get(assets.handle::<Texture>("shine")), State::Ready(_)), "through the TXI file of wall");
    let rigs = assets.rigs(assets.handle("hero")).expect("what moves the model is there too");
    assert_eq!(rigs.iter().map(|rig| rig.supermodel).collect::<Vec<_>>(), [ResRef::new("above"), None]);
    assert!(rigs[1].find_animation("WALK").is_some_and(|walk| walk.length == 1.5));
    assert_eq!(assets.get(assets.handle::<Model>("above")), State::Waiting, "only its rig is needed");
    assert_eq!(assets.get(assets.handle::<Shape>("hero")), State::Waiting, "nobody asked for it");
    assert_eq!((assets.problems(), assets.usage().loaded), (vec![], 5));
}

#[test]
fn a_model_of_ours_brings_the_pictures_inside_it() {
    let install = small_scene("ours");
    let picture = |color: [u8; 4]| png(8, 8, |_, _| color);
    let crate_with = |color| Squares {
        nodes: vec![("lid", ""), ("front", "")],
        materials: vec![
            r#""pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0},"extras":{"kind":"wood"}"#,
            r#""emissiveTexture":{"index":1},"emissiveFactor":[1,1,1]"#,
        ],
        pictures: vec![picture(color), picture([0, 0, 200, 255])],
    };
    install.write("ours/dantooine/hero.glb", &crate_with([200, 0, 0, 255]).file());
    install.write("ours/broken.glb", &crate_with([0; 4]).file()[..300]);
    let layers = install.layers().with_folder(Layer::Remaster, install.path("ours")).expect("the folder is there");
    let assets = assets(layers, Some(install.path("store")));
    let [ours, theirs, broken] = ["own/hero", "hero", "own/broken"].map(|name| assets.handle::<Model>(name));
    let holds = [ours, theirs, broken].map(|model| assets.hold(model, Priority::Now));
    finish(&assets);
    let State::Ready(model) = holds[0].get() else { panic!("{:?}", assets.problems()) };
    let kinds = model.meshes.iter().map(|mesh| mesh.material.own.as_ref().and_then(|own| own.kind.as_deref()));
    assert_eq!(kinds.collect::<Vec<_>>(), [Some("wood"), None]);
    assert!(assets.is_complete(ours));
    let State::Ready(theirs) = holds[1].get() else { panic!("the model of the game has the same name") };
    assert!(theirs.meshes.iter().all(|mesh| mesh.material.own.is_none()));
    assert!(matches!(holds[2].get(), State::StandIn(_)));
    let problems = assets.problems();
    assert!(problems.len() == 1 && problems[0].text.starts_with("broken.glb: glTF, byte"), "{problems:?}");

    let color = assets.handle::<Texture>("own/hero#0");
    let State::Ready(texture) = assets.get(color) else { panic!("it came with the model") };
    assert_eq!((texture.width, texture.format, texture.levels.len()), (8, TextureFormat::Bc7, 4));
    let before = assets.take_data(color).expect("nobody took it");
    install.write("ours/dantooine/hero.glb", &crate_with([20, 200, 0, 255]).file());
    assets.refresh().expect("the folders can be listed");
    finish(&assets);
    assert_ne!(assets.take_data(color).expect("it was loaded again"), before, "somebody has changed the model");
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
}

#[test]
fn what_is_dropped_before_its_turn_is_not_loaded() {
    let install = small_scene("dropped");
    let (assets, thread) = waiting_assets(install.layers());
    let [wall, shine] = ["wall", "shine"].map(|name| assets.handle::<Texture>(name));
    drop(assets.hold(wall, Priority::Now));
    assets.ask(shine, Priority::Ahead);
    drop(thread);
    finish(&assets);
    assert_eq!(assets.get(wall), State::Waiting);
    assert!(matches!(assets.get(shine), State::Ready(_)), "asked for, and there is room");
}

#[test]
fn what_is_asked_for_brings_what_it_needs_and_stays_while_there_is_room() {
    let install = small_scene("asked");
    let assets = install.assets();
    let hero = assets.handle::<Model>("hero");
    assets.ask(hero, Priority::Ahead);
    finish(&assets);
    assert!(assets.is_complete(hero));
    let usage = assets.usage();
    assert_eq!((usage.loaded, usage.held_bytes), (5, 0));
    assets.set_budget(usage.bytes - 1);
    assert_eq!(assets.get(hero), State::Waiting, "it was loaded first");
    assert_eq!(assets.usage().loaded, 4);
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
    assets.restore_data(wall);
    finish(&assets);
    assert!(assets.take_data(wall).is_some(), "the graphics card was reset");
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
fn a_running_program_notices_changed_files() {
    let install = small_scene("watched");
    let assets = install.assets();
    let _held = assets.hold(assets.handle::<Model>("hero"), Priority::Now);
    finish(&assets);
    let watch = assets.watch().expect("folders can be watched");
    let mut seen = 0;
    assets.changes(&mut seen);
    install.write("Override/wall.tga", &tga(8, BLUE));
    let start = Instant::now();
    let changed = loop {
        let changed = assets.changes(&mut seen);
        if !changed.is_empty() {
            break changed;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "nobody noticed");
        thread::sleep(Duration::from_millis(5));
    };
    let wall = assets.handle::<Texture>("wall");
    assert_eq!(changed, [wall.into_any()], "nothing else was loaded again");
    assert!(matches!(assets.get(wall), State::Ready(texture) if texture.width == 8));
    drop(assets);
    drop(watch);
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

/// The picture of a saved game, in whose place the player saves another one.
#[test]
fn the_program_shows_pictures_that_are_no_files() {
    const NAME: &str = "save:000002 - Game1";
    let install = small_scene("made");
    let assets = install.stored_assets();
    let hold = assets.hold(assets.handle::<Texture>(NAME), Priority::Now);
    finish(&assets);
    assert!(matches!(hold.get(), State::StandIn(_)), "nobody has made it yet");
    for side in [4, 8] {
        assets.change_layers(|layers| layers.add_picture(NAME, tga(side, RED)));
        finish(&assets);
        assert!(matches!(hold.get(), State::Ready(texture) if texture.width == u32::from(side)));
    }
    // It has nothing to do with the module.
    assets.change_layers(|layers| layers.set_game(install.layers().game().clone()));
    finish(&assets);
    assert!(matches!(hold.get(), State::Ready(texture) if texture.width == 8));
}

#[test]
fn the_urgent_goes_first() {
    let files = ["t0.tga", "t1.tga", "t2.tga", "t3.tga"].map(|name| (name, tga(4, RED)));
    let install = TestInstall::new("urgent", &files);
    let (assets, thread) = waiting_assets(install.layers());
    let handles: Vec<Handle<Texture>> = (0..4).map(|i| assets.handle(&format!("t{i}"))).collect();
    let _ahead: Vec<_> = handles.iter().map(|handle| assets.hold(*handle, Priority::Ahead)).collect();
    let _soon = assets.hold(handles[2], Priority::Soon);
    let _now = assets.hold(handles[3], Priority::Now);
    drop(thread);
    finish(&assets);
    assert_eq!(assets.changes(&mut 0), [3, 2, 0, 1].map(|i| handles[i].into_any()));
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
        let found = layers.find_all(name, ResType::TGA);
        found.iter().map(|found| (found.layer(), found.place().into_owned())).collect()
    };
    let place = |layer, place: &str| (layer, place.to_owned());
    let below = [place(Layer::Mods, "Override/wall.tga"), place(Layer::Game, "data/base.bif")];
    assert_eq!(places(&game, "wall"), below);
    assert_eq!(places(&all, "wall")[..2], [place(Layer::Settings, "wall.tga"), place(Layer::Remaster, "wall.tga")]);
    assert_eq!(places(&all, "wall")[2..], below);
    assert_eq!(places(&all, "new_one"), [place(Layer::Remaster, "deep/new_one.tga")]);
    assert!(all.names(ResType::TGA).contains("new_one"));

    let assets = assets(all, None);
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
