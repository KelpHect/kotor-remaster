//! Definitions that must not build, and what the compiler says about them.
//!
//! Each file in `tests/refused` has comments of the form `//~ part of the message` on the lines that are wrong.

use std::path::Path;
use std::process::Command;
use std::{env, fs};

#[test]
fn wrong_definitions_do_not_build() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<_> = fs::read_dir(here.join("tests/refused"))
        .expect("the folder of cases is there")
        .map(|entry| entry.expect("a readable folder").path())
        .collect();
    let project = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refused");
    let mut manifest = format!(
        "[package]\nname = 'refused'\nedition = '2024'\n[workspace]\n[dependencies]\nke-reflect.path = '{}'\n",
        here.display()
    );
    for case in &cases {
        let name = case.file_stem().expect("a file").display();
        manifest += &format!("[[example]]\nname = '{name}'\npath = '{}'\n", case.display());
    }
    fs::create_dir_all(project.join("src")).expect("the target folder is writable");
    fs::write(project.join("src/lib.rs"), "").expect("the target folder is writable");
    fs::write(project.join("Cargo.toml"), manifest).expect("the target folder is writable");

    let output = Command::new(env::var_os("CARGO").unwrap_or("cargo".into()))
        .args(["check", "--examples", "--keep-going", "--offline", "--message-format=short"])
        .current_dir(&project)
        .output()
        .expect("cargo runs");
    let messages = String::from_utf8_lossy(&output.stderr);
    for case in &cases {
        let file = case.file_name().expect("a file").to_string_lossy();
        let source = fs::read_to_string(case).expect("the case is a text");
        let expected: Vec<(String, &str)> = source
            .lines()
            .zip(1..)
            .filter_map(|(line, number)| Some((format!("{file}:{number}:"), line.split_once("//~ ")?.1)))
            .collect();
        assert!(!expected.is_empty(), "{file} doesn't say what is wrong");
        for (place, text) in expected {
            let found = messages.lines().any(|line| line.contains(&place) && line.contains(text));
            assert!(found, "{place} should say `{text}`. The compiler says:\n{messages}");
        }
    }
}
