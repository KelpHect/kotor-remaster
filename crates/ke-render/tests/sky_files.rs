//! The files in `content/sky`: they can be read, and each area has a planet.

use std::fs;
use std::path::{Path, PathBuf};

use ke_render::sky::{AreaSky, Planet};

/// The files in a folder with their texts.
fn files(folder: &Path) -> Vec<(PathBuf, String)> {
    let entries = fs::read_dir(folder).expect("a readable folder").map(|entry| entry.expect("a readable entry").path());
    let files = entries.filter(|path| path.is_file());
    files.map(|path| (path.clone(), fs::read_to_string(path).expect("a readable file"))).collect()
}

#[test]
fn every_file_can_be_read_and_every_area_has_a_planet_with_a_sun() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/sky");
    for (path, text) in files(&folder.join("planets")) {
        let planet = Planet::from_text(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!((1..=2).contains(&planet.suns.len()), "{}: one or two suns", path.display());
        assert!(!planet.sources.is_empty(), "{}: nobody knows where the numbers come from", path.display());
    }
    let areas = files(&folder);
    assert!(!areas.is_empty());
    for (path, text) in areas {
        let sky = AreaSky::from_text(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let planet = folder.join(format!("planets/{}.json", sky.planet));
        assert!(planet.is_file(), "{}: there is no planet `{}`", path.display(), sky.planet);
    }
}
