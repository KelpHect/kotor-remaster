//! What a checkup says about folders that aren't as they should be.

use std::fs;

use ke_formats::{Checkup, Game, Install, ReadError};

use crate::install::{TestInstall, X, key_and_bif};

#[test]
fn a_folder_without_either_game_is_refused() {
    let install = TestInstall::new("other", X, &[]);
    fs::remove_file(install.0.join("swkotor.exe")).expect("it was written before");
    let error = Install::open(&install.0).map(|_| ()).expect_err("another game with a key file");
    assert!(matches!(error, ReadError::NoGame(_)), "{error}");
    let checkup = Checkup::of(&install.0);
    assert!(checkup.game.is_none() && !checkup.is_whole(), "{checkup}");

    fs::remove_file(install.0.join("chitin.key")).expect("it was written before");
    assert!(Checkup::of(&install.0).to_string().ends_with("no Knights of the Old Republic\n  missing: chitin.key"));
}

#[test]
fn a_checkup_names_everything_that_is_wrong() {
    let install = TestInstall::new(
        "checkup",
        X,
        &[
            ("modules/end_m01aa.rim", X),
            ("modules/end_m01ab.mod", X),
            ("modules/new_place.mod", X),
            ("Override/B.TGA", &[]),
            ("Override/a.tga", &[]),
            ("lips/localization.mod", X),
        ],
    );
    install.write("patch.erf", b"ERF V1.0");
    let (_, bif) = key_and_bif(X);
    install.write("data/base.bif", &[&bif[..], b"more"].concat());
    let checkup = Checkup::of(&install.0);
    let text = checkup.to_string();
    let has = |line: &str| text.lines().any(|found| found.trim_start().starts_with(line));
    assert!(checkup.game == Some(Game::K1) && checkup.version.is_none() && !checkup.is_whole(), "{text}");
    for line in [
        "changed: swkotor.exe isn't that of version 1.0.3: SHA-256 e3b0c442",
        "changed: data/base.bif has 53 bytes instead of 49",
        "missing: dialog.tlk",
        "missing: modules/end_m01aa_s.rim",
        "missing: lips/end_m01aa_loc.mod",
        "missing: streamwaves",
        "missing: TexturePacks/swpc_tex_tpa.erf",
        "changed: Override has files that aren't from the game: a.tga and 1 more",
        "changed: modules has files that aren't from the game: end_m01ab.mod and 1 more",
    ] {
        assert!(has(line), "{line}\n{text}");
    }
    assert!(text.contains("patch.erf: ERF, byte 8"), "{text}");
    assert!(!has("missing: modules/end_m01ab"), "a .mod file replaces both\n{text}");
    assert!(!has("missing: modules/end_m01aa.rim") && !has("missing: lips/localization.mod"), "{text}");
    assert!(!has("missing: modules/001ebo"), "that is a module of the other game\n{text}");
}
