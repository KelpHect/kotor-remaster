//! Converts all content of both games.

mod common;

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use ke_assets::{
    AssetKind, Assets, Geometry, Layers, Mesh, MeshKind, Meshlet, Model, Options, Priority, State, module_assets,
};
use ke_formats::model::{self, MeshKind as FileKind, NodeKind};
use ke_formats::{Install, ResId, ResRef, ResType};
use ke_jobs::Background;
use ke_math::Vec3;

fn install(variable: &str) -> Install {
    Install::open(env::var_os(variable).expect("the variable names the folder of the game")).expect("a whole install")
}

fn folder_size(folder: &Path) -> u64 {
    let files = fs::read_dir(folder).expect("the store is a folder");
    files.map(|file| file.and_then(|file| fs::metadata(file.path())).map_or(0, |file| file.len())).sum()
}

/// Converts everything into an empty store and starts again with it.
fn everything_converts(variable: &str, names: u32) {
    let install = install(variable);
    let store = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{variable}-store"));
    let _ = fs::remove_dir_all(&store);
    let background = Background::for_this_machine().expect("threads start");
    let open = || {
        let options = Options { store: Some(store.clone()), store_budget: 1 << 34, budget: 1 << 30 };
        Assets::new(Layers::new(install.resources().clone()), &background, &options)
    };
    let start = Instant::now();
    let assets = open();
    assets.convert_all();
    assert_eq!(assets.usage().to_convert, names);
    assert!(assets.wait_for_conversion(Duration::from_secs(1200)), "{assets:?}");
    let (time, usage) = (start.elapsed(), assets.usage());
    println!("{} assets in {:.1} s, {} MB", usage.converted, time.as_secs_f32(), folder_size(&store) >> 20);
    assert_eq!(assets.problems(), []);
    // Some names have the same content.
    assert!(usage.converted <= names && usage.converted > names * 9 / 10, "{usage:?}");
    drop(assets);

    let start = Instant::now();
    let assets = open();
    println!("the store opens in {:.0} ms", start.elapsed().as_secs_f32() * 1000.0);
    assets.convert_all();
    assert!(assets.wait_for_conversion(Duration::from_secs(1200)), "{assets:?}");
    println!("nothing left to convert after {:.2} s", start.elapsed().as_secs_f32());
    assert_eq!(assets.usage().converted, 0);
    drop(assets);
    fs::remove_dir_all(store).expect("nobody uses it any more");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everything_of_k1_converts() {
    everything_converts("KOTOR_INSTALL", 3 * 2832 + 10_474);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn everything_of_k2_converts() {
    everything_converts("KOTOR2_INSTALL", 3 * 3237 + 9055);
}

/// Every module says what it is made of, and no name leads to nothing.
fn modules_name_what_exists(variable: &str) {
    let install = install(variable);
    let files = fs::read_dir(install.root().join("modules")).expect("the game has modules");
    let names = files.filter_map(|file| file.ok()?.file_name().into_string().ok()).map(|name| name.to_lowercase());
    let modules: Vec<String> = names.filter_map(|name| Some(name.strip_suffix("_s.rim")?.to_owned())).collect();
    let mut unknown = BTreeSet::new();
    for module in &modules {
        let mut game = install.resources().clone();
        game.mount_module(ResRef::new(module).expect("a short name"), None).expect("the module is whole");
        let names = module_assets(&game).unwrap_or_else(|error| panic!("{module}: {error}"));
        assert!(names.iter().any(|(kind, _)| *kind == AssetKind::Model), "{module} has a room at least");
        let layers = Layers::new(game);
        let is_unknown = |(kind, name): &(AssetKind, Box<str>)| match kind {
            AssetKind::Texture => layers.find_texture(name).is_none(),
            _ => layers.find(name, ResType::MDL).is_none(),
        };
        unknown.extend(names.into_iter().filter(is_unknown).map(|(kind, name)| format!("{kind} {name}")));
    }
    assert!(modules.len() > 80, "{modules:?}");
    assert_eq!(unknown, BTreeSet::new());
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn modules_of_k1_name_what_exists() {
    modules_name_what_exists("KOTOR_INSTALL");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn modules_of_k2_name_what_exists() {
    modules_name_what_exists("KOTOR2_INSTALL");
}

/// The data of a model, read as a shader does.
struct Data<'a>(&'a [u8]);

impl Data<'_> {
    fn word(&self, at: u32) -> u32 {
        let at = at as usize;
        u32::from_le_bytes(self.0[at..at + 4].try_into().expect("four bytes"))
    }

    fn float(&self, at: u32) -> f32 {
        f32::from_bits(self.word(at))
    }

    fn vector(&self, at: u32) -> Vec3 {
        Vec3::new(self.float(at), self.float(at + 4), self.float(at + 8))
    }

    /// `None` for one without a length.
    fn direction(&self, at: u32) -> Option<Vec3> {
        let word = self.word(at);
        if word == Meshlet::NO_DIRECTION {
            return None;
        }
        let part = |bits: u32| f32::from((bits as u16).cast_signed()) / 32_767.0;
        let (x, y) = (part(word), part(word >> 16));
        let z = 1.0 - x.abs() - y.abs();
        let fold = (-z).max(0.0);
        Some(Vec3::new(x - fold.copysign(x), y - fold.copysign(y), z).normalize())
    }
}

/// How far the converted vertices are from those of the file at most.
#[derive(Clone, Copy, Debug, Default)]
struct Worst {
    normal: f32,
    weight: f32,
    meshlets: u32,
    vertices: u64,
    triangles: u64,
}

fn direction_error(converted: Option<Vec3>, exact: Vec3) -> f32 {
    match (converted, exact.try_normalize()) {
        (Some(converted), Some(exact)) => converted.distance(exact),
        (None, None) => 0.0,
        other => panic!("{exact:?} became {other:?}"),
    }
}

/// Draws a mesh from the data and compares every triangle with that of the file.
fn check_mesh(name: ResRef, mesh: &Mesh, file: &model::Mesh, data: &Data<'_>, worst: &mut Worst) {
    let Geometry { positions, surfaces, tangents, pulls, constraints, meshlets, triangles, .. } = mesh.geometry;
    let mut file_triangles = file.triangles.iter();
    for number in 0..mesh.levels[0].count {
        let at = (meshlets + number * Meshlet::BYTES as u32) as usize;
        let meshlet = Meshlet::read(data.0[at..at + Meshlet::BYTES].try_into().expect("32 bytes"));
        worst.meshlets += 1;
        worst.vertices += u64::from(meshlet.vertices);
        for triangle in 0..u32::from(meshlet.triangles) {
            let corners = data.word(triangles + (meshlet.first_triangle + triangle) * 4).to_le_bytes();
            let expected = file_triangles.next().expect("no more triangles than the file has");
            worst.triangles += 1;
            for (corner, expected) in corners.into_iter().zip(expected.map(usize::from)) {
                assert!(corner < meshlet.vertices);
                let vertex = meshlet.first_vertex + u32::from(corner);
                let position = data.vector(positions + vertex * 12);
                assert_eq!(position, file.positions[expected], "{name}: a vertex has moved");
                assert!(
                    position.distance(meshlet.center) <= meshlet.radius * 1.000_01,
                    "{name}: outside of its meshlet"
                );
                let surface = surfaces + vertex * 12;
                worst.normal = worst.normal.max(direction_error(data.direction(surface), file.normals[expected]));
                if let Some(at) = file.texture_coordinates.get(expected) {
                    let stored = [data.word(surface + 4), data.word(surface + 8)];
                    assert_eq!(stored, at.to_array().map(f32::to_bits), "{name}: the texture has moved");
                }
                if let Some(lightmap) = mesh.geometry.lightmap {
                    let stored = [0, 4].map(|part| data.word(lightmap + vertex * 8 + part));
                    let exact = file.lightmap_coordinates[expected].to_array().map(f32::to_bits);
                    assert_eq!(stored, exact, "{name}: the light has moved");
                }
                if let (Some(tangents), Some(frame)) = (tangents, file.tangents.get(expected)) {
                    for (i, exact) in (0..).zip([frame.along_v, frame.against_u, frame.normal]) {
                        let stored = data.direction(tangents + vertex * 12 + i * 4);
                        worst.normal = worst.normal.max(direction_error(stored, exact));
                    }
                }
                if let (Some(pulls), FileKind::Skin(skin)) = (pulls, &file.kind) {
                    let words = [0, 4].map(|half| data.word(pulls + vertex * 12 + half));
                    let weights = [words[0] & 0xffff, words[0] >> 16, words[1] & 0xffff, words[1] >> 16];
                    for (stored, exact) in weights.into_iter().zip(skin.weights[expected]) {
                        worst.weight = worst.weight.max((stored as f32 / 65_535.0 - exact).abs());
                    }
                    assert_eq!(data.word(pulls + vertex * 12 + 8).to_le_bytes(), skin.joints[expected]);
                }
                if let (Some(constraints), FileKind::Dangly(cloth)) = (constraints, &file.kind) {
                    assert_eq!(data.float(constraints + vertex * 4), cloth.constraints[expected]);
                }
            }
        }
    }
    assert!(file_triangles.next().is_none(), "{name}: a triangle is missing");
    if let MeshKind::Skin(bones) = &mesh.kind {
        assert!(bones.iter().all(|bone| bone.bounds.radius.is_finite()));
    }
}

/// Compares every vertex and triangle that is drawn with the files.
fn nothing_moves(variable: &str) {
    let install = install(variable);
    let resources = install.resources();
    let options = Options { store: None, store_budget: 0, budget: 0 };
    let background = Background::for_this_machine().expect("threads start");
    let assets = Assets::new(Layers::new(resources.clone()), &background, &options);
    let mut worst = Worst::default();
    for names in resources.names(ResType::MDL).chunks(48) {
        let holds: Vec<_> = names
            .iter()
            .map(|name| {
                let handle = assets.handle::<Model>(name.as_str());
                (*name, assets.hold(handle, Priority::Now))
            })
            .collect();
        common::finish(&assets);
        for (name, hold) in holds {
            let State::Ready(converted) = hold.get() else { panic!("{:?}", assets.problems()) };
            let data = assets.take_data(hold.handle()).unwrap_or_default();
            let read = |kind| resources.read(ResId::new(name, kind)).expect("readable");
            let file = model::Model::read(&read(ResType::MDL), &read(ResType::MDX)).expect("undamaged");
            let is_drawn = |mesh: &&model::Mesh| {
                mesh.render && !mesh.triangles.is_empty() && !matches!(mesh.kind, FileKind::Walkmesh(_))
            };
            let drawn = file.nodes.iter().filter_map(|node| match &node.kind {
                NodeKind::Mesh(mesh) => Some(&**mesh),
                _ => None,
            });
            assert_eq!(converted.meshes.len(), drawn.clone().filter(is_drawn).count(), "{name}");
            for (mesh, file) in converted.meshes.iter().zip(drawn.filter(is_drawn)) {
                check_mesh(name, mesh, file, &Data(&data), &mut worst);
            }
        }
    }
    let fill = |count: u64| count as f32 / worst.meshlets as f32;
    println!("{worst:?}: {:.1} vertices and {:.1} triangles in a meshlet", fill(worst.vertices), fill(worst.triangles));
    assert!(worst.normal < 1e-4 && worst.weight < 2.5e-5, "{worst:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn no_vertex_of_k1_moves() {
    nothing_moves("KOTOR_INSTALL");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn no_vertex_of_k2_moves() {
    nothing_moves("KOTOR2_INSTALL");
}
