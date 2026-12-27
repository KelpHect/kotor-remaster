use std::fs;
use std::path::Path;

use ke_jobs::Workers;
use ke_reflect::json;
use ke_worlds::{Maps, Moon};

const ROWS: usize = 128;

fn moons() -> Vec<(String, Moon)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/worlds");
    let mut moons: Vec<(String, Moon)> = fs::read_dir(folder)
        .expect("the folder is in the repository")
        .map(|entry| entry.expect("it can be listed").path())
        .map(|path| {
            let text = fs::read_to_string(&path).expect("a file of text");
            let moon = json::from_document(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            (path.display().to_string(), moon)
        })
        .collect();
    moons.sort_by(|a, b| a.0.cmp(&b.0));
    moons
}

fn build(moon: &Moon, threads: usize) -> Maps {
    moon.build(&Workers::new(threads).expect("threads start"), ROWS)
}

fn first() -> Moon {
    moons().swap_remove(0).1
}

#[test]
fn a_file_gives_the_same_maps_on_any_number_of_threads() {
    assert_eq!(build(&first(), 0), build(&first(), 5));
}

#[test]
fn another_seed_is_another_moon() {
    let moon = first();
    assert_ne!(build(&moon, 3).height, build(&Moon { seed: moon.seed + 1, ..moon }, 3).height);
}

#[test]
fn the_edges_of_the_map_meet() {
    // One small map is all chance, so this looks at the mean of several moons.
    let moon = first();
    let maps: Vec<Maps> = (0..8).map(|seed| build(&Moon { seed, ..moon.clone() }, 3)).collect();
    let width = 2 * ROWS;
    let step = |a: usize, b: usize| -> f64 {
        let rows = maps.iter().flat_map(|map| map.height.chunks(width));
        rows.map(|row| f64::from(row[a].abs_diff(row[b]))).sum::<f64>() / (maps.len() * ROWS) as f64
    };
    let elsewhere = (1..width).map(|column| step(column - 1, column)).sum::<f64>() / (width - 1) as f64;
    let edge = step(width - 1, 0);
    assert!(edge < 1.4 * elsewhere, "{edge} across the edge, {elsewhere} elsewhere");
}

#[test]
fn bare_rock_is_as_dark_as_real_rock() {
    for (name, moon) in moons() {
        let maps = build(&moon, 3);
        let sum: f64 = maps.color.iter().flatten().map(|c| (f64::from(*c) / 255.0).powf(2.2)).sum();
        let mean = sum / (maps.color.len() * 3) as f64;
        assert!((0.04..0.75).contains(&mean), "{name} throws back {mean}");
    }
}

#[test]
fn heights_use_the_whole_range() {
    let maps = build(&first(), 3);
    assert_eq!(maps.height.iter().min(), Some(&0));
    assert_eq!(maps.height.iter().max(), Some(&u16::MAX));
    assert!(maps.highest - maps.lowest > 3000.0, "{} to {} m", maps.lowest, maps.highest);
}
