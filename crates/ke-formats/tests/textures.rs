//! Reads all textures of both games.

use std::{env, thread};

use ke_formats::texture::{Arrangement, Texture};
use ke_formats::{Install, ResType, Resource};

/// How many textures of each arrangement an install has, after reading all of them.
fn count(variable: &str) -> [usize; 3] {
    let root = env::var(variable).expect("the variable names the folder of the game");
    let resources = Install::open(root).expect("a whole install").every_resource().expect("no damaged archive");
    let textures: Vec<&Resource> =
        resources.iter().filter(|resource| [ResType::TPC, ResType::TGA].contains(&resource.id().kind)).collect();
    let share = textures.len().div_ceil(thread::available_parallelism().map_or(1, usize::from));
    let read = |textures: &[&Resource]| {
        textures.iter().fold([0; 3], |mut counts, resource| {
            let (id, bytes) = (resource.id(), resource.read().expect("readable"));
            let texture = Texture::read(id.kind, &bytes).unwrap_or_else(|error| panic!("{id}: {error}"));
            counts[match texture.arrangement {
                Arrangement::Single => 0,
                Arrangement::Cube => 1,
                Arrangement::Frames { .. } => 2,
            }] += 1;
            counts
        })
    };
    thread::scope(|scope| {
        let threads: Vec<_> = textures.chunks(share).map(|textures| scope.spawn(|| read(textures))).collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("every texture reads"))
            .fold([0; 3], |sum, part| std::array::from_fn(|i| sum[i] + part[i]))
    })
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_texture_of_k1_reads() {
    assert_eq!(count("KOTOR_INSTALL"), [16_827, 189, 121]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_texture_of_k2_reads() {
    assert_eq!(count("KOTOR2_INSTALL"), [15_217, 126, 286]);
}
