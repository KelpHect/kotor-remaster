//! Which of several resources with the same name the games use, with a made-up install.

use std::fs;
use std::path::{Path, PathBuf};

use ke_formats::gff::Gender;
use ke_formats::{
    Archive, ArchiveKind, ArchiveWriter, Checkup, ErfStamp, Game, Install, ReadError, ResId, ResRef, ResType,
    Resources, RimLayout, Screen, StoredName, Stream, TextureQuality,
};

/// A folder that is deleted at the end of the test.
struct TestInstall(PathBuf);

impl Drop for TestInstall {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn id(name: &str) -> ResId {
    let (name, extension) = name.split_once('.').expect("a name with an extension");
    ResId::new(ResRef::new(name).expect("short"), ResType::from_extension(extension).expect("a known type"))
}

fn resref(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

/// An archive in which every resource contains the place it lies in.
fn archive(place: &str, names: &[&str]) -> Vec<u8> {
    let mut writer = ArchiveWriter::new();
    for name in names {
        let id = id(name);
        writer.add(StoredName::from(id.name), id.kind, place.as_bytes());
    }
    if place.ends_with(".rim") {
        writer.into_rim(RimLayout::Spaced)
    } else if place.ends_with(".erf") {
        writer.into_erf(ArchiveKind::Erf, ErfStamp::default())
    } else {
        writer.into_erf(ArchiveKind::Mod, ErfStamp::default())
    }
}

/// A key file that lists `names`, and the BIF file with their contents.
fn key_and_bif(names: &[&str]) -> (Vec<u8>, Vec<u8>) {
    let words = |values: &[u32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let (count, content) = (names.len() as u32, b"data/base.bif");
    let mut bif = b"BIFFV1  ".to_vec();
    bif.extend(words(&[count, 0, 20]));
    for number in 0..count {
        bif.extend(words(&[number, 20 + count * 16, content.len() as u32, 0]));
    }
    bif.extend(content);

    let path = b"data\\base.bif\0";
    let mut key = b"KEY V1  ".to_vec();
    key.extend(words(&[1, count, 64, 76 + path.len() as u32]));
    key.resize(64, 0);
    key.extend(words(&[bif.len() as u32, 76]));
    key.extend((path.len() as u16).to_le_bytes());
    key.extend(1_u16.to_le_bytes());
    key.extend(path);
    for (number, name) in (0_u32..).zip(names) {
        let id = id(name);
        key.extend(StoredName::from(id.name).to_bytes());
        key.extend(id.kind.0.to_le_bytes());
        key.extend(number.to_le_bytes());
    }
    (key, bif)
}

impl TestInstall {
    /// An install whose files contain the names after them. Every loose file contains its own path.
    fn new(test: &str, base: &[&str], files: &[(&str, &[&str])]) -> Self {
        let this = Self(std::env::temp_dir().join(format!("ke-formats-{test}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&this.0);
        let (key, bif) = key_and_bif(base);
        this.write("chitin.key", &key);
        this.write("data/base.bif", &bif);
        if !files.iter().any(|(place, _)| *place == "swkotor2.exe") {
            this.write("swkotor.exe", b"");
        }
        for (place, names) in files {
            this.write(place, &if names.is_empty() { place.as_bytes().to_vec() } else { archive(place, names) });
        }
        this
    }

    fn write(&self, place: &str, bytes: &[u8]) {
        let path = self.0.join(place);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the temporary folder can be written");
        fs::write(path, bytes).expect("the temporary folder can be written");
    }

    fn open(&self) -> Install {
        Install::open(&self.0).expect("the made-up install is complete")
    }
}

/// Every place that has the resource, the one the game uses first. Checks that each is read from where it says.
fn places(resources: &Resources, name: &str) -> Vec<String> {
    let found: Vec<_> = resources.find_all(id(name)).collect();
    for resource in &found {
        let content = resource.read().expect("readable");
        assert_eq!(String::from_utf8_lossy(&content), resource.place(), "{name}");
        assert_eq!(resource.size(), content.len() as u64);
    }
    assert_eq!(
        resources.find(id(name)).map(|first| first.place().into_owned()),
        found.first().map(|first| first.place().into_owned())
    );
    found.iter().map(|resource| resource.place().into_owned()).collect()
}

const X: &[&str] = &["x.tga"];

#[test]
fn searches_the_five_groups_and_the_newest_first() {
    let install = TestInstall::new(
        "groups",
        X,
        &[
            ("Override/x.tga", &[]),
            ("movies/x.tga", &[]),
            ("streamwaves/x.tga", &[]),
            ("streammusic/x.tga", &[]),
            ("Override/textures.erf", X),
            ("patch.erf", X),
            ("rims/global.rim", X),
            ("rims/mainmenu.rim", X),
            ("rims/m01aa_a.rim", X),
            ("rims/m01aa_adx.rim", X),
            ("modules/m01aa_s.rim", X),
            ("modules/m01aa.rim", X),
            ("lips/m01aa_loc.mod", X),
            ("lips/localization.mod", X),
            ("TexturePacks/swpc_tex_gui.erf", X),
            ("TexturePacks/swpc_tex_tpa.erf", X),
            ("TexturePacks/swpc_tex_tpc.erf", X),
        ],
    );
    let install = install.open();
    assert_eq!(install.game(), Game::K1);
    let mut resources = install.resources().clone();
    resources.mount_screen(Screen::MainMenu).expect("undamaged");
    resources.mount_module(resref("M01AA"), None).expect("undamaged");
    let all = [
        "streammusic/x.tga",
        "streamwaves/x.tga",
        "movies/x.tga",
        "Override/x.tga",
        "patch.erf",
        "Override/textures.erf",
        "modules/m01aa.rim",
        "modules/m01aa_s.rim",
        "rims/m01aa_adx.rim",
        "rims/m01aa_a.rim",
        "rims/mainmenu.rim",
        "rims/global.rim",
        "lips/localization.mod",
        "lips/m01aa_loc.mod",
        "TexturePacks/swpc_tex_gui.erf",
        "TexturePacks/swpc_tex_tpa.erf",
        "data/base.bif",
    ];
    assert_eq!(places(&resources, "x.tga"), all);

    resources.unmount_module();
    resources.unmount_screen();
    resources.set_texture_quality(TextureQuality::Low).expect("undamaged");
    let start: Vec<&str> =
        all[..6].iter().copied().chain([all[11], all[14], "TexturePacks/swpc_tex_tpc.erf", all[16]]).collect();
    assert_eq!(places(&resources, "x.tga"), start, "only what was mounted at the start is left");
    assert_eq!(places(install.resources(), "x.tga").len(), 10, "the copy has changed, the install hasn't");
}

#[test]
fn a_mod_file_replaces_both_module_archives() {
    let install = TestInstall::new(
        "mod",
        X,
        &[
            ("modules/m01aa.mod", X),
            ("modules/m01aa.rim", X),
            ("modules/m01aa_s.rim", X),
            ("rims/global.rim", X),
            ("lips/localization.mod", X),
        ],
    );
    let mut resources = install.open().resources().clone();
    resources.mount_module(resref("m01aa"), None).expect("undamaged");
    assert_eq!(
        places(&resources, "x.tga"),
        ["rims/global.rim", "modules/m01aa.mod", "lips/localization.mod", "data/base.bif"],
        "global.rim wins, because every RIM file is searched before any ERF file"
    );
}

#[test]
fn a_saved_module_replaces_the_area_but_not_its_scripts() {
    let install = TestInstall::new(
        "saved",
        X,
        &[("modules/m01aa.rim", &["module.ifo"]), ("modules/m01aa_s.rim", X), ("lips/localization.mod", X)],
    );
    let mut resources = install.open().resources().clone();
    let place = "SAVEGAME.sav/m01aa.sav";
    let saved = Archive::from_bytes(place, archive(place, &["module.ifo", "x.tga"])).expect("valid");
    resources.mount_module(resref("m01aa"), Some(saved)).expect("undamaged");
    assert_eq!(places(&resources, "module.ifo"), [place]);
    assert_eq!(places(&resources, "x.tga"), ["modules/m01aa_s.rim", place, "lips/localization.mod", "data/base.bif"]);
}

#[test]
fn the_next_module_takes_the_place_of_the_last() {
    let install = TestInstall::new(
        "next",
        X,
        &[
            ("modules/m01aa.rim", X),
            ("modules/m01aa_s.rim", X),
            ("lips/m01aa_loc.mod", X),
            ("modules/m02aa.rim", X),
            ("lips/localization.mod", X),
        ],
    );
    let mut resources = install.open().resources().clone();
    resources.mount_module(resref("m01aa"), None).expect("undamaged");
    resources.mount_module(resref("m02aa"), None).expect("undamaged");
    assert_eq!(places(&resources, "x.tga"), ["modules/m02aa.rim", "lips/localization.mod", "data/base.bif"]);
}

#[test]
fn the_place_of_a_texture_counts_before_its_format() {
    let install = TestInstall::new(
        "textures",
        &["a.tpc", "b.tpc", "c.tpc", "d.tpc", "d.tga", "e.tga", "f.tga", "f.dds"],
        &[
            ("Override/a.tga", &[]),
            ("patch.erf", &["b.tpc", "c.tga"]),
            ("rims/global.rim", &["b.tga"]),
            ("TexturePacks/swpc_tex_gui.erf", &["a.tpc", "c.tpc"]),
        ],
    );
    let install = install.open();
    let texture = |name| {
        let found = install
            .resources()
            .find_texture(resref(name))
            .map(|found| (found.id().to_string(), found.place().into_owned()));
        found.unwrap_or_default()
    };
    let is = |id: &str, place: &str| (id.to_owned(), place.to_owned());
    assert_eq!(texture("a"), is("a.tga", "Override/a.tga"));
    assert_eq!(texture("b"), is("b.tga", "rims/global.rim"), "though patch.erf is searched before");
    assert_eq!(texture("c"), is("c.tpc", "TexturePacks/swpc_tex_gui.erf"), "both ERF files are the same kind of place");
    assert_eq!(texture("d"), is("d.tpc", "data/base.bif"));
    assert_eq!(texture("e"), is("e.tga", "data/base.bif"));
    assert_eq!(texture("f"), is("f.dds", "data/base.bif"));
    assert_eq!(texture("g"), Default::default());
}

#[test]
fn folders_in_override_count_only_in_k2() {
    let files: &[(&str, &[&str])] = &[
        ("Override/x.tga", &[]),
        ("Override/a/x.tga", &[]),
        ("Override/a/y.tga", &[]),
        ("Override/a/deep/z.tga", &[]),
        ("Override/b/y.tga", &[]),
    ];
    let k1 = TestInstall::new("inner-k1", &["w.tga"], files);
    let k1 = k1.open().resources().clone();
    assert_eq!(places(&k1, "x.tga"), ["Override/x.tga"]);
    assert_eq!(places(&k1, "y.tga"), [""; 0]);

    let k2 = TestInstall::new("inner-k2", &["w.tga"], &[files, &[("swkotor2.exe", &[])]].concat());
    let k2 = k2.open();
    assert_eq!(k2.game(), Game::K2);
    assert_eq!(places(k2.resources(), "x.tga"), ["Override/x.tga"], "the folder itself comes first");
    assert_eq!(places(k2.resources(), "y.tga"), ["Override/a/y.tga"], "then the first folder in it");
    assert_eq!(places(k2.resources(), "z.tga"), [""; 0], "folders below these don't count");
}

#[test]
fn k2_adds_conversations_and_the_folder_of_a_language() {
    let files: &[(&str, &[&str])] = &[
        ("swkotor2.exe", &[]),
        ("Override/x.tga", &[]),
        ("localized/french/override/x.tga", &[]),
        ("movies/x.tga", &[]),
        ("streammusic/x.tga", &[]),
        ("modules/001ebo.rim", X),
        ("modules/001ebo_s.rim", X),
        ("modules/001ebo_dlg.erf", X),
        ("lips/001ebo_loc.mod", X),
        ("lips/localization.mod", X),
        ("localized/french/modules/001ebo_s.rim", X),
        ("localized/french/modules/001ebo_dlg.erf", X),
        ("localized/french/lips/001ebo_loc.mod", X),
        ("TexturePacks/swpc_tex_tpa.erf", X),
        ("players.erf", X),
    ];
    let install = TestInstall::new("k2", X, files);
    let mut resources = install.open().resources().clone();
    resources.mount_module(resref("001EBO"), None).expect("undamaged");
    assert_eq!(
        places(&resources, "x.tga"),
        [
            "movies/x.tga",
            "localized/french/override/x.tga",
            "Override/x.tga",
            "modules/001ebo.rim",
            "localized/french/modules/001ebo_s.rim",
            "localized/french/modules/001ebo_dlg.erf",
            "modules/001ebo_dlg.erf",
            "localized/french/lips/001ebo_loc.mod",
            "lips/localization.mod",
            "lips/001ebo_loc.mod",
            "TexturePacks/swpc_tex_tpa.erf",
            "data/base.bif",
        ]
    );

    install.write("modules/001ebo.mod", &archive("modules/001ebo.mod", X));
    resources.mount_module(resref("001EBO"), None).expect("undamaged");
    let modules: Vec<_> = places(&resources, "x.tga").into_iter().filter(|place| place.contains("modules")).collect();
    assert_eq!(modules, ["modules/001ebo.mod"], "a .mod file replaces the conversations too");
}

#[test]
fn streamed_sounds_come_from_their_own_folders() {
    let sound = |install: &Install, stream, name| {
        install.find_stream(stream, resref(name)).map(|sound| {
            assert_eq!(String::from_utf8(sound.read().expect("readable")).expect("a path"), sound.place());
            sound.place().into_owned()
        })
    };
    let k1 = TestInstall::new(
        "streams-k1",
        X,
        &[
            ("streamwaves/m01aa/tras02/nm01aatras02000_.wav", &[]),
            ("streamwaves/n_carth_hit.wav", &[]),
            ("streammusic/mus_theme.wav", &[]),
            ("streammusic/mus_theme.mp3", &[]),
            ("streamsounds/al_wind.wav", &[]),
        ],
    );
    let k1 = k1.open();
    let voice = sound(&k1, Stream::Voice, "nm01aatras02000_");
    assert_eq!(voice.as_deref(), Some("streamwaves/m01aa/tras02/nm01aatras02000_.wav"));
    assert_eq!(sound(&k1, Stream::Voice, "n_carth_hit").as_deref(), Some("streamwaves/n_carth_hit.wav"));
    assert_eq!(sound(&k1, Stream::Music, "mus_theme").as_deref(), Some("streammusic/mus_theme.mp3"));
    assert_eq!(sound(&k1, Stream::Effect, "al_wind").as_deref(), Some("streamsounds/al_wind.wav"));
    assert_eq!(sound(&k1, Stream::Voice, "al_wind"), None);

    let k2 = TestInstall::new(
        "streams-k2",
        X,
        &[
            ("swkotor2.exe", &[]),
            ("streamvoice/001/intro/001intro002.wav", &[]),
            ("streamvoice/001/intro/001intro003.wav", &[]),
            ("localized/german/streamvoice/001/intro/001intro002.wav", &[]),
        ],
    );
    let k2 = k2.open();
    let voice = sound(&k2, Stream::Voice, "001intro002");
    assert_eq!(voice.as_deref(), Some("localized/german/streamvoice/001/intro/001intro002.wav"));
    let voice = sound(&k2, Stream::Voice, "001intro003");
    assert_eq!(voice.as_deref(), Some("streamvoice/001/intro/001intro003.wav"));
}

#[test]
fn texts_come_from_the_folder_of_the_language() {
    let talk_table = |language: u32, text: &[u8]| {
        let mut file = b"TLK V3.0".to_vec();
        for value in [language, 1, 60, 1, 0, 0, 0, 0, 0, 0, 0, text.len() as u32, 0] {
            file.extend(value.to_le_bytes());
        }
        [file, text.to_vec()].concat()
    };
    let install = TestInstall::new("texts", X, &[("swkotor2.exe", &[]), ("localized/polish/override/x.tga", &[])]);
    assert!(install.open().talk_table().is_err_and(|error| error.to_string().contains("dialog.tlk")), "there is none");
    let text = |gender| install.open().talk_table().expect("valid").text(0, gender).into_owned();
    install.write("dialog.tlk", &talk_table(0, b"Yes, master."));
    assert_eq!(text(Gender::Female), "Yes, master.");
    install.write("localized/polish/dialog.tlk", &talk_table(5, b"Zrobi\xb3em to."));
    install.write("localized/polish/dialogF.tlk", &talk_table(5, b"Zrobi\xb3am to."));
    assert_eq!((text(Gender::Male), text(Gender::Female)), ("Zrobiłem to.".into(), "Zrobiłam to.".into()));
    install.write("localized/polish/dialogF.tlk", b"TLK V3.0");
    let error = install.open().talk_table().expect_err("the second file is cut off").to_string();
    assert!(error.contains("dialogF.tlk: TLK, byte 8"), "{error}");
}

#[test]
fn a_module_that_cannot_be_mounted_changes_nothing() {
    let install = TestInstall::new("missing", X, &[("modules/m01aa.rim", X), ("modules/m01aa_s.rim", X)]);
    let mut resources = install.open().resources().clone();
    resources.mount_module(resref("m01aa"), None).expect("undamaged");
    let error = resources.mount_module(resref("m02aa"), None).expect_err("there is no such module");
    assert!(error.to_string().contains("m02aa.rim"), "{error}");
    install.write("modules/m03aa.rim", b"RIM V1.0");
    let error = resources.mount_module(resref("m03aa"), None).expect_err("the file is cut off");
    assert!(matches!(error, ReadError::Format { .. }), "{error}");
    assert_eq!(places(&resources, "x.tga")[0], "modules/m01aa.rim");
}

#[test]
fn names_what_is_missing() {
    let install =
        TestInstall::new("names", &["b.2da", "a.2da", "a.tga"], &[("Override/A.2DA", &[]), ("Override/c.2da", &[])]);
    let resources = install.open().resources().clone();
    assert_eq!(resources.names(ResType::TWO_DA), [resref("a"), resref("b"), resref("c")]);
    assert_eq!(places(&resources, "a.2da"), ["Override/A.2DA", "data/base.bif"]);
    let error = resources.read(id("d.2da")).expect_err("not there");
    assert_eq!(error.to_string(), "d.2da is in none of the mounted archives and folders");
}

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

#[test]
fn a_missing_or_damaged_base_archive_is_named() {
    let open = |install: &TestInstall| Install::open(&install.0).map(|_| ()).expect_err("not complete").to_string();
    let install = TestInstall::new("damaged", X, &[]);
    fs::remove_file(install.0.join("data/base.bif")).expect("it was written before");
    assert!(open(&install).contains("base.bif"));
    let (_, bif) = key_and_bif(X);
    for length in 0..bif.len() {
        install.write("data/base.bif", &bif[..length]);
        assert!(open(&install).contains("BIF, byte"), "{length} bytes of the BIF file");
    }
    install.write("data/base.bif", &bif);
    let (key, _) = key_and_bif(X);
    for length in 0..key.len() {
        install.write("chitin.key", &key[..length]);
        assert!(open(&install).contains("KEY, byte"), "{length} bytes of the key file");
    }
    let (key, _) = key_and_bif(&["x.tga", "y.tga"]);
    install.write("chitin.key", &key);
    assert!(open(&install).contains("y.tga is resource 1 of BIF 0"), "the BIF file has only one resource");
    assert!(Install::open(Path::new("no such folder")).is_err());
}
