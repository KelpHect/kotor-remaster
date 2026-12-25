//! The files in `content/light`: they can be read, and the sun stands where the original shows it.

use std::path::PathBuf;
use std::{env, fs};

use ke_assets::Layers;
use ke_formats::{Install, ResRef};
use ke_render::AreaLight;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/light")
}

#[test]
fn every_file_can_be_read_and_has_the_usual_form() {
    let mut count = 0;
    for entry in fs::read_dir(folder()).expect("a readable folder") {
        let path = entry.expect("a readable entry").path();
        let text = fs::read_to_string(&path).expect("a readable file").replace("\r\n", "\n");
        let light = AreaLight::from_text(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(text == light.to_text(), "{}: `find_light ... write=yes` gives it its usual form", path.display());
        let sun = light.sun.map_or(0.0, |sun| sun.light.max_element());
        assert!(sun < 2.0 && light.sky.max_element() < 1.5, "{}: brighter than any lightmap", path.display());
        count += 1;
    }
    assert!(count > 200, "{count} areas");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_lightmaps_of_a_beach_know_the_sun_that_is_painted_on_its_sky() {
    let install = Install::open(env::var_os("KOTOR_INSTALL").expect("it names an install")).expect("an install");
    // The bright spot in the sky of all four beaches of the Unknown World stands at 147 degrees.
    for (module, area) in
        [("unk_m41aa", "m41aa"), ("unk_m41ab", "m41ab"), ("unk_m41ac", "m41ac"), ("unk_m41ad", "m41ad")]
    {
        let mut resources = install.resources().clone();
        resources.mount_module(ResRef::new(module).expect("a name"), None).expect("a whole module");
        let light = AreaLight::find(&Layers::new(resources), ResRef::new(area).expect("a name"));
        let sun = light.sun.unwrap_or_else(|| panic!("{area}: no sun"));
        assert!((sun.direction - 147.0).abs() < 12.0 && (15.0..35.0).contains(&sun.height), "{area}: {sun:?}");
    }
}
