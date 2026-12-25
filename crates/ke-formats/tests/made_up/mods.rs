//! Mods over a game, after the C++ engine's `test_mods.cpp`.

use std::path::Path;

use ke_formats::{Game, ModOverlap, ModVersion, Mods, ReadError, ResType, Resources, TwoDa};

use crate::install::{TestInstall, id, resref};

/// A folder with mods beside a small game.
fn folder(test: &str, files: &[(&str, String)]) -> TestInstall {
    let install = TestInstall::new(&format!("mods-{test}"), &["base.2da"], &[]);
    for (place, text) in files {
        install.write(place, text.as_bytes());
    }
    install
}

fn discover(install: &TestInstall, game: Game) -> Mods {
    Mods::discover(&install.0.join("mods"), game)
}

fn manifest(id: &str, more: &str) -> String {
    format!("id = {id}\nversion = 1.0\napi = 1\n{more}")
}

fn table(rows: &str) -> String {
    format!("2DA V2.0\n\n   name value\n{rows}")
}

fn order(mods: &Mods) -> String {
    mods.iter().map(|one| one.id.as_str()).collect::<Vec<_>>().join(",")
}

/// Whether a mod was left out for a reason that contains `problem`.
fn left_out(mods: &Mods, name: &str, problem: &str) -> bool {
    mods.errors.iter().any(|error| error.name == name && error.problem.contains(problem))
}

/// Loads one mod with this manifest, and gives the reason if it can't.
fn parse(text: &str) -> Result<Mods, String> {
    let install = folder("parse", &[("mods/a/mod.ini", text.into())]);
    let mods = discover(&install, Game::K1);
    match &mods.errors[..] {
        [] => Ok(mods),
        [error, ..] => Err(error.to_string()),
    }
}

#[test]
fn versions_are_compared_by_number() {
    let version = |text: &str| text.parse::<ModVersion>();
    assert_eq!(version("1.2.3"), Ok(ModVersion([1, 2, 3])));
    assert_eq!(version("2"), Ok(ModVersion([2, 0, 0])));
    assert!(version("1.10") > version("1.9.9"));
    for bad in ["", "1.", ".1", "1.2.3.4", "1.x", "v1", "-1", "+1", "1 .2"] {
        assert_eq!(version(bad), Err(()), "{bad}");
    }
    assert_eq!(ModVersion([1, 4, 0]).to_string(), "1.4.0");
}

#[test]
fn reads_a_manifest() {
    let text = "\u{feff}# comment\r\nid = a\r\nName = HD UI\r\nversion = 1.4\r\napi = 1\r\ngame = KotOR1\r\n\
                author = Somebody\r\nafter = b, c\r\nfuture_key = for a later version\r\n";
    let mods = parse(text).expect("a good manifest");
    let one = mods.iter().next().expect("one mod");
    assert_eq!((one.name.as_str(), one.author.as_str(), one.version), ("HD UI", "Somebody", ModVersion([1, 4, 0])));
    let mods = parse(&manifest("a", "")).expect("a good manifest");
    assert_eq!(mods.iter().next().map(|one| one.name.as_str()), Some("a"), "without a name the id is shown");
}

#[test]
fn says_what_is_wrong_with_a_manifest() {
    for (text, problem) in [
        ("version = 1\napi = 1\n", "`id` is missing"),
        ("id = a\napi = 1\n", "`version` is missing"),
        ("id = a\nversion = 1\n", "`api` is missing"),
        ("id = Bad Id\nversion = 1\napi = 1\n", "mod.ini, line 1: an id has"),
        ("id = ../up\nversion = 1\napi = 1\n", "an id has"),
        ("id = a\nid = b\n", "line 2: `id` is set twice"),
        ("id = a\n\nnonsense\n", "line 3: `key = value` expected"),
        ("id = a\nversion = one\napi = 1\n", "line 2: a version looks like"),
        ("id = a\nversion = 1\napi = 2\n", "needs version 2 of the rules"),
        (&manifest("a", "game = kotor3\n"), "line 4: `game` is"),
        (&manifest("a", "game = kotor2\n"), "for the other game"),
        (&manifest("a", "requires = b >= x\n"), "line 4: bad version in `b >= x`"),
        (&manifest("a", "after = b, C\n"), "line 4: bad id `C`"),
        (&manifest("b", ""), "must be named after the mod, `b`"),
    ] {
        let error = parse(text).expect_err(problem);
        assert!(error.starts_with("a: ") && error.contains(problem), "{error}");
    }
}

#[test]
fn mods_are_ordered_by_name_and_moved_only_as_far_as_needed() {
    let install = folder(
        "order",
        &[
            ("mods/zeta/mod.ini", manifest("zeta", "")),
            ("mods/alpha/mod.ini", manifest("alpha", "requires = zeta\n").replace("1.0", "2.5.1")),
            ("mods/mid/mod.ini", manifest("mid", "after = zeta, not-installed\n")),
            ("mods/_parked/mod.ini", "not even a manifest".into()),
            ("mods/notes/readme.txt", "no manifest here".into()),
        ],
    );
    let mods = discover(&install, Game::K1);
    assert_eq!((order(&mods).as_str(), &mods.errors[..]), ("zeta,alpha,mid", &[][..]));
    assert_eq!(mods.fingerprint(), "zeta@1.0.0;alpha@2.5.1;mid@1.0.0");
    assert_eq!(mods.warnings.iter().map(|warning| warning.name.as_str()).collect::<Vec<_>>(), ["notes"]);

    install.write("mods/load_order.txt", b"# newest last\r\nmid\r\n\r\nzeta\r\nzeta\r\n");
    let mods = discover(&install, Game::K1);
    assert_eq!((order(&mods).as_str(), mods.errors.len(), mods.warnings.len()), ("zeta,mid", 0, 2));

    install.write("mods/load_order.txt", b"alpha\nghost\n");
    let mods = discover(&install, Game::K1);
    assert_eq!(order(&mods), "");
    assert!(left_out(&mods, "alpha", "requires `zeta`") && left_out(&mods, "ghost", "load_order.txt"));

    let none = Mods::discover(Path::new("no such folder"), Game::K1);
    assert_eq!((order(&none).as_str(), none.errors.len()), ("", 0));
}

#[test]
fn mods_that_cannot_work_are_left_out_with_those_that_need_them() {
    let install = folder(
        "rejects",
        &[
            ("mods/sequel/mod.ini", manifest("sequel", "game = kotor2\n")),
            ("mods/badtable/mod.ini", manifest("badtable", "")),
            ("mods/badtable/2da/feat.2da", "this is not a table".into()),
            ("mods/base/mod.ini", manifest("base", "").replace("1.0", "1.2")),
            ("mods/needs-new/mod.ini", manifest("needs-new", "requires = base >= 1.3\n")),
            ("mods/needs-chain/mod.ini", manifest("needs-chain", "requires = needs-new\n")),
            ("mods/rival/mod.ini", manifest("rival", "conflicts = base\n")),
        ],
    );
    let mods = discover(&install, Game::K1);
    assert_eq!(order(&mods), "base");
    assert!(left_out(&mods, "sequel", "for the other game"));
    assert!(left_out(&mods, "badtable", "2da/feat.2da: 2DA, byte 0"), "{:?}", mods.errors);
    assert!(left_out(&mods, "needs-new", "requires `base` 1.3.0 or later, not 1.2.0"));
    assert!(left_out(&mods, "needs-chain", "requires `needs-new`"));
    assert!(left_out(&mods, "rival", "conflicts with `base`"));
    assert!(discover(&install, Game::K2).iter().any(|one| one.id == "sequel"));
}

#[test]
fn only_the_mods_on_a_circle_are_blamed_for_it() {
    let install = folder(
        "circles",
        &[
            ("mods/a/mod.ini", manifest("a", "after = b\n")),
            ("mods/b/mod.ini", manifest("b", "requires = a\n")),
            ("mods/follows/mod.ini", manifest("follows", "after = a\n")),
            ("mods/needs/mod.ini", manifest("needs", "requires = b\n")),
            ("mods/needs-more/mod.ini", manifest("needs-more", "requires = needs\nafter = follows\n")),
            ("mods/self/mod.ini", manifest("self", "after = self\n")),
            ("mods/zz/mod.ini", manifest("zz", "after = follows\n")),
        ],
    );
    let mods = discover(&install, Game::K1);
    assert_eq!(order(&mods), "follows,zz", "a mod that only comes after one on the circle still works");
    for name in ["a", "b", "self"] {
        assert!(left_out(&mods, name, "waits for itself"), "{name}");
    }
    assert!(left_out(&mods, "needs", "requires `b`") && left_out(&mods, "needs-more", "requires `needs`"));
    assert_eq!(mods.errors.len(), 5);
}

#[test]
fn files_of_the_last_mod_win_and_changes_to_tables_add_up() {
    let install = folder(
        "mounted",
        &[
            ("Override/shared.txi", "Override/shared.txi".into()),
            ("Override/untouched.txi", "Override/untouched.txi".into()),
            ("Override/stats.2da", table("0 base 10\n1 base 20\n")),
            ("mods/first/mod.ini", manifest("first", "")),
            ("mods/first/override/Shared.TXI", "mods/first/override/Shared.TXI".into()),
            ("mods/first/override/only_first.txi", "mods/first/override/only_first.txi".into()),
            ("mods/first/override/nested/deep.txi", "ignored".into()),
            ("mods/first/2da/stats.2da", table("1 first 21\n2 first 30\n")),
            ("mods/first/2da/readme.txt", "ignored".into()),
            ("mods/second/mod.ini", manifest("second", "after = first\n")),
            ("mods/second/Override/shared.txi", "mods/second/override/shared.txi".into()),
            ("mods/second/2da/Stats.2da", table("2 **** 31\n")),
            ("mods/second/2da/brandnew.2da", table("0 made 1\n")),
        ],
    );
    let mods = discover(&install, Game::K1);
    assert_eq!((order(&mods).as_str(), &mods.errors[..]), ("first,second", &[][..]));
    let warnings: Vec<String> = mods.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        warnings,
        [
            "first: override/nested is a folder; only files directly in override count",
            "first: 2da/readme.txt is not a table"
        ]
    );
    let overlap = |what: &str| ModOverlap { what: what.into(), winner: "second".into(), loser: "first".into() };
    assert_eq!(mods.overlaps(), [overlap("shared.txi"), overlap("2da:stats")]);

    let mut resources = install.open().resources().clone();
    let place = |resources: &Resources, name| {
        let resource = resources.find(id(name))?;
        assert_eq!(String::from_utf8(resource.read().expect("readable")).expect("a path"), resource.place());
        Some(resource.place().into_owned())
    };
    let cell = |table: &TwoDa, row: &str, column: &str| {
        let row = table.row(row).expect("there is such a row");
        table.text(row, table.column(column)).unwrap_or_default().to_owned()
    };
    mods.mount(&mut resources);
    assert_eq!(place(&resources, "shared.txi").as_deref(), Some("mods/second/override/shared.txi"));
    assert_eq!(place(&resources, "only_first.txi").as_deref(), Some("mods/first/override/only_first.txi"));
    assert_eq!(place(&resources, "untouched.txi").as_deref(), Some("Override/untouched.txi"));
    assert_eq!(place(&resources, "deep.txi"), None);

    let stats = mods.table(&resources, resref("STATS")).expect("the game has it");
    let rows: Vec<_> = ["0", "1", "2"].map(|row| (cell(&stats, row, "name"), cell(&stats, row, "value"))).into();
    let row = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(rows, [row("base", "10"), row("first", "21"), row("first", "31")], "**** leaves a cell alone");
    assert_eq!(stats.rows(), 3);
    let brandnew = mods.table(&resources, resref("brandnew")).expect("a change makes it");
    assert_eq!(cell(&brandnew, "0", "name"), "made");
    assert!(matches!(mods.table(&resources, resref("nothing")), Err(ReadError::Missing(_))));

    Mods::default().mount(&mut resources);
    assert_eq!(place(&resources, "shared.txi").as_deref(), Some("Override/shared.txi"), "the mods are gone");
}

#[test]
fn a_mod_covers_every_archive_and_stays_on_top() {
    let archives: &[(&str, &[&str])] = &[
        ("patch.erf", &["x.tga"]),
        ("modules/m01aa.rim", &["x.tga"]),
        ("modules/m01aa_s.rim", &["x.tga"]),
        ("streammusic/x.tga", &[]),
    ];
    let install = TestInstall::new("mods-top", &["x.tga"], archives);
    install.write("mods/one/mod.ini", manifest("one", "").as_bytes());
    install.write("mods/one/override/x.tga", b"mods/one/override/x.tga");
    let mut resources = install.open().resources().clone();
    discover(&install, Game::K1).mount(&mut resources);
    resources.mount_module(resref("m01aa"), None).expect("undamaged");
    let first = resources.find(id("x.tga")).expect("many have it");
    assert_eq!(first.place(), "mods/one/override/x.tga");
    assert_eq!(resources.find_texture(resref("x")).map(|found| found.place().into_owned()), Some(first.place().into()));
    assert_eq!(resources.names(ResType::TGA), [resref("x")]);
}
