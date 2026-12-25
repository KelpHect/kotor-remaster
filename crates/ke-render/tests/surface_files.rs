//! The files in `content/surfaces`: they can be read, and say what every surface of both games is made of.

use std::path::{Path, PathBuf};
use std::{env, fs};

use ke_formats::{Install, ResRef};
use ke_reflect::json;
use ke_render::surfaces::{SurfaceBook, SurfaceList, SurfaceLooks, shown_textures};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/surfaces")
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).expect("a readable file").replace("\r\n", "\n")
}

#[test]
fn every_file_can_be_read_and_has_the_usual_form() {
    let looks = text(&folder().join("looks.json"));
    assert!(looks == json::to_document(&SurfaceLooks::shipped()), "looks.json isn't in the usual form");
    let book = SurfaceBook::read(&folder()).unwrap_or_else(|error| panic!("{error}"));
    assert!(book.listed().len() > 3000, "{} textures", book.listed().len());
    for entry in fs::read_dir(folder().join("textures")).expect("a readable folder") {
        let path = entry.expect("a readable entry").path();
        let list = SurfaceList::from_text(&text(&path)).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(
            text(&path) == list.to_text(),
            "{}: `find_surfaces ... write=yes` gives the file its usual form",
            path.display()
        );
        for name in list.kinds.keys() {
            assert!(ResRef::new(name).is_some_and(|short| short.as_str() == name), "{}: {name}", path.display());
        }
        let stray = list.details.keys().find(|name| !list.kinds.contains_key(*name));
        assert_eq!(stray, None, "{}: a detail belongs into the list that has the kind", path.display());
    }
}

fn every_surface_is_listed(install: &str) {
    let install = env::var_os(install).expect("the folder of the game");
    let install = Install::open(PathBuf::from(install)).expect("a complete game");
    let book = SurfaceBook::read(&folder()).unwrap_or_else(|error| panic!("{error}"));
    let shown = shown_textures(&install).expect("a readable game");
    assert!(shown.len() > 1500, "{} textures", shown.len());
    let missing: Vec<&String> = shown.keys().filter(|name| !book.listed().contains_key(*name)).collect();
    assert!(missing.is_empty(), "`find_surfaces ... write=yes` adds what is missing: {missing:?}");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_surface_of_k1_is_listed() {
    every_surface_is_listed("KOTOR_INSTALL");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_surface_of_k2_is_listed() {
    every_surface_is_listed("KOTOR2_INSTALL");
}
