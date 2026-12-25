//! The files in `content/water`: they can be read, and name all water of both games.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::{env, fs};

use ke_assets::Layers;
use ke_formats::gff::Gff;
use ke_formats::{Install, ResId, ResRef, ResType, Resources};
use ke_reflect::json;
use ke_render::water::{AreaWater, Liquids, MeshName, Scenery, survey};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/water")
}

fn file_of(area: &str) -> Option<AreaWater> {
    let path = folder().join(format!("{area}.json"));
    let text = fs::read_to_string(&path).ok()?;
    Some(AreaWater::from_text(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display())))
}

/// The areas that have a file.
fn areas_with_file() -> BTreeSet<String> {
    let entries = fs::read_dir(folder()).expect("a readable folder");
    let names = entries.map(|entry| {
        entry.expect("a readable entry").path().file_stem().expect("a name").to_string_lossy().into_owned()
    });
    names.filter(|name| name != "liquids").collect()
}

#[test]
fn every_file_can_be_read_and_names_known_liquids() {
    let liquids = Liquids::shipped();
    let text = fs::read_to_string(folder().join("liquids.json")).expect("a readable file").replace("\r\n", "\n");
    assert!(text == json::to_document(&liquids), "liquids.json isn't in the usual form");
    let areas = areas_with_file();
    assert!(areas.len() > 40, "{areas:?}");
    for area in areas {
        let water = file_of(&area).expect("it is in the folder");
        let path = folder().join(format!("{area}.json"));
        let text = fs::read_to_string(path).expect("it was just read").replace("\r\n", "\n");
        assert!(text == water.to_text(), "{area}: `find_water ... write=yes` gives the file its usual form");
        let named = water.bodies.iter().map(|body| &body.liquid).chain(water.falls.iter().map(|fall| &fall.liquid));
        for liquid in named.chain(water.below.iter().map(|below| &below.liquid)) {
            assert!(liquids.find(liquid).is_some(), "{area}: there is no liquid `{liquid}`");
        }
        let mut names: Vec<&str> = water.bodies.iter().map(|body| body.name.as_str()).collect();
        names.extend(water.falls.iter().map(|fall| fall.name.as_str()));
        let different: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(different.len(), names.len(), "{area}: two bodies have one name: {names:?}");
    }
}

fn meshes(water: &AreaWater) -> BTreeSet<MeshName> {
    let bodies = water.bodies.iter().flat_map(|body| &body.meshes);
    bodies.chain(water.falls.iter().flat_map(|fall| &fall.meshes)).cloned().collect()
}

/// Searches a whole game and compares what it finds with the files.
fn no_water_is_missing(variable: &str, expected_areas: usize) {
    let install = Install::open(env::var_os(variable).expect("the variable names an install")).expect("an install");
    let (mut seen, mut with_water) = (BTreeSet::new(), 0);
    let mut check = |resources: &Resources, area: ResRef| {
        // An area for the developers' own tests, which no player gets to see.
        if !seen.insert(area) || area.as_str() == "mqatester" {
            return;
        }
        let scenery = Scenery::read(&Layers::new(resources.clone()), area).expect("a layout");
        let found = survey(&scenery);
        let file = file_of(area.as_str()).unwrap_or_default();
        let missing: Vec<_> = meshes(&found).difference(&meshes(&file)).cloned().collect();
        assert!(missing.is_empty(), "{area}: the file doesn't name {missing:?}");
        assert_eq!(found.below.is_some(), file.below.is_some(), "{area}: under water or not");
        let there: BTreeSet<_> = scenery.parts.iter().map(|part| part.name.clone()).collect();
        let gone: Vec<_> = meshes(&file).into_iter().chain(file.painted).filter(|name| !there.contains(name)).collect();
        assert!(gone.is_empty(), "{area}: there are no meshes {gone:?}");
        with_water += usize::from(!file.bodies.is_empty() || !file.falls.is_empty() || file.below.is_some());
    };
    for entry in fs::read_dir(install.root().join("modules")).expect("modules") {
        let path = entry.expect("a readable entry").path();
        let name = path.file_stem().expect("a name").to_string_lossy().to_ascii_lowercase();
        let Some(module) = ResRef::new(name.trim_end_matches("_s").trim_end_matches("_dlg")) else { continue };
        let mut resources = install.resources().clone();
        resources.mount_module(module, None).expect("a whole module");
        let info = resources
            .read(ResId::new(ResRef::new("module").expect("a name"), ResType::IFO))
            .expect("every module has one");
        let info = Gff::read(&info).expect("a whole file");
        for area in info.root.list("Mod_Area_list").iter().filter_map(|area| area.resref("Area_Name")) {
            check(&resources, area);
        }
    }
    for area in install.resources().names(ResType::LYT) {
        check(install.resources(), area);
    }
    assert_eq!(with_water, expected_areas, "areas with water");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn no_water_of_k1_is_missing() {
    no_water_is_missing("KOTOR_INSTALL", 31);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn no_water_of_k2_is_missing() {
    no_water_is_missing("KOTOR2_INSTALL", 18);
}
