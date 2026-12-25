//! Reads all models of both games.

use std::collections::HashMap;
use std::{env, thread};

use ke_formats::model::{Mesh, MeshKind, Model};
use ke_formats::{Install, ResType, Resource};
use ke_math::{Quat, Vec3};

/// What a whole install must hold, and how far its skins may be off at rest.
struct Expected {
    models: usize,
    nodes: usize,
    clips: usize,
    skins: usize,
}

/// Where the vertices of a mesh are when nothing moves: with the bones, and with the mesh's node.
fn skin_error(model: &Model, places: &[(Quat, Vec3)], node: usize, mesh: &Mesh) -> f32 {
    let MeshKind::Skin(skin) = &mesh.kind else { return 0.0 };
    let mut worst = 0.0_f32;
    for ((position, weights), joints) in mesh.positions.iter().zip(&skin.weights).zip(&skin.joints) {
        let pulled = weights.iter().zip(joints).filter(|(weight, _)| **weight > 0.0).map(|(weight, joint)| {
            let bone = &skin.bones[usize::from(*joint)];
            let (turn, place) = places[bone.node];
            (place + turn * (bone.rotation * *position + bone.translation)) * *weight
        });
        let (turn, place) = places[node];
        // A few shipped vertices have weights that don't add up to 1.
        if (weights.iter().sum::<f32>() - 1.0).abs() < 1e-3 {
            worst = worst.max(pulled.sum::<Vec3>().distance(place + turn * *position));
        }
    }
    assert!(model.nodes.len() == places.len());
    worst
}

fn every_model_reads(variable: &str, expected: &Expected) {
    let root = env::var(variable).expect("the variable names the folder of the game");
    let resources = Install::open(root).expect("a whole install").every_resource().expect("no damaged archive");
    let of_kind = |kind| resources.iter().filter(move |resource: &&Resource| resource.id().kind == kind);
    let vertices: HashMap<_, _> = of_kind(ResType::MDX).map(|mdx| (mdx.id().name, mdx)).collect();
    let near: HashMap<_, _> = of_kind(ResType::MDX).map(|mdx| ((mdx.id().name, mdx.place()), mdx)).collect();
    let models: Vec<&Resource> = of_kind(ResType::MDL).collect();
    let share = models.len().div_ceil(thread::available_parallelism().map_or(1, usize::from));
    let read = |models: &[&Resource]| {
        let (mut nodes, mut clips, mut skins, mut worst) = (0, 0, 0, 0.0_f32);
        for resource in models {
            let name = resource.id().name;
            let mdx =
                near.get(&(name, resource.place())).or_else(|| vertices.get(&name)).expect("every MDL has an MDX");
            let (mdl, mdx) = (resource.read().expect("readable"), mdx.read().expect("readable"));
            let model = Model::read(&mdl, &mdx).unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut places: Vec<(Quat, Vec3)> = Vec::with_capacity(model.nodes.len());
            for node in &model.nodes {
                let (turn, place) = node.parent.map_or((Quat::IDENTITY, Vec3::ZERO), |parent| places[parent]);
                places.push((turn * node.orientation, place + turn * node.position));
            }
            for (index, node) in model.nodes.iter().enumerate() {
                let Some(mesh) = node.mesh() else { continue };
                skins += usize::from(matches!(mesh.kind, MeshKind::Skin(_)));
                worst = worst.max(skin_error(&model, &places, index, mesh));
            }
            nodes += model.nodes.len();
            clips += model.animations.len();
        }
        (nodes, clips, skins, worst)
    };
    let parts: Vec<_> = thread::scope(|scope| {
        let threads: Vec<_> = models.chunks(share).map(|models| scope.spawn(|| read(models))).collect();
        threads.into_iter().map(|thread| thread.join().expect("every model reads")).collect()
    });
    let sum = |of: fn(&(usize, usize, usize, f32)) -> usize| parts.iter().map(of).sum::<usize>();
    let found = (models.len(), sum(|part| part.0), sum(|part| part.1), sum(|part| part.2));
    assert_eq!(found, (expected.models, expected.nodes, expected.clips, expected.skins));
    let worst = parts.iter().map(|part| part.3).fold(0.0, f32::max);
    assert!(worst < 1.1e-3, "a skin at rest is {worst} m off");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_model_of_k1_reads_and_its_skins_fit_the_bones() {
    every_model_reads("KOTOR_INSTALL", &Expected { models: 3072, nodes: 117_931, clips: 7143, skins: 1033 });
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_model_of_k2_reads_and_its_skins_fit_the_bones() {
    every_model_reads("KOTOR2_INSTALL", &Expected { models: 3240, nodes: 88_864, clips: 7397, skins: 1414 });
}
