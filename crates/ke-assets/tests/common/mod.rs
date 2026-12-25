//! Made-up installs with made-up content.

#![allow(dead_code, reason = "every test program uses another part of this")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use ke_assets::{Assets, Layers, Options};
use ke_formats::model::made_up;
use ke_formats::{Game, Install, ResId, ResRef, ResType, StoredName};
use ke_jobs::Background;

/// More memory than any made-up content takes.
pub const PLENTY: u64 = 1 << 30;

/// A folder with a small game, which is deleted at the end of the test.
pub struct TestInstall(PathBuf);

impl Drop for TestInstall {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl TestInstall {
    /// A game whose base archive holds these files.
    pub fn new(test: &str, base: &[(&str, Vec<u8>)]) -> Self {
        let this = Self(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test} {}", std::process::id())));
        let (key, bif) = key_and_bif(base);
        this.write("chitin.key", &key);
        this.write("data/base.bif", &bif);
        this.write("swkotor.exe", b"");
        this.write("Override/readme.txt", b"");
        this
    }

    pub fn path(&self, place: &str) -> PathBuf {
        self.0.join(place)
    }

    pub fn write(&self, place: &str, bytes: &[u8]) {
        let path = self.path(place);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folder for tests can be written");
        fs::write(path, bytes).expect("the folder for tests can be written");
    }

    pub fn open(&self) -> Install {
        Install::open(&self.0).expect("the made-up install is complete")
    }

    pub fn layers(&self) -> Layers {
        Layers::new(self.open().resources().clone())
    }

    /// Assets of this game, loaded by two threads and converted anew every time.
    pub fn assets(&self) -> Assets {
        assets(self.layers(), None)
    }

    /// Assets of this game that are stored in its folder `store`.
    pub fn stored_assets(&self) -> Assets {
        assets(self.layers(), Some(self.path("store")))
    }
}

/// Assets loaded by two threads.
pub fn assets(layers: Layers, store: Option<PathBuf>) -> Assets {
    Assets::new(layers, &Background::new(2).expect("threads start"), &Options { store, budget: PLENTY })
}

/// Assets loaded by one thread, which starts when the sender is dropped. Until then a test can ask for things in any order.
pub fn waiting_assets(layers: Layers) -> (Assets, Sender<()>) {
    let background = Background::new(1).expect("a thread starts");
    let (is_busy, busy) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut requests = background.requests();
    requests.ask(move || {
        is_busy.send(()).expect("this function waits for it");
        // Nothing is ever sent.
        let _ = released.recv();
    });
    // Requests that are dropped before their work has begun skip it.
    busy.recv().expect("the thread runs");
    (Assets::new(layers, &background, &Options { store: None, budget: PLENTY }), release)
}

/// A key file that lists these files, and the archive that holds them.
fn key_and_bif(files: &[(&str, Vec<u8>)]) -> (Vec<u8>, Vec<u8>) {
    let words = |values: &[u32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let count = files.len() as u32;
    let mut bif = b"BIFFV1  ".to_vec();
    bif.extend(words(&[count, 0, 20]));
    let mut offset = 20 + count * 16;
    for (number, (_, content)) in (0..).zip(files) {
        bif.extend(words(&[number, offset, content.len() as u32, 0]));
        offset += content.len() as u32;
    }
    files.iter().for_each(|(_, content)| bif.extend(content));

    let path = b"data\\base.bif\0";
    let mut key = b"KEY V1  ".to_vec();
    key.extend(words(&[1, count, 64, 76 + path.len() as u32]));
    key.resize(64, 0);
    key.extend(words(&[bif.len() as u32, 76]));
    key.extend((path.len() as u16).to_le_bytes());
    key.extend(1_u16.to_le_bytes());
    key.extend(path);
    for (number, (name, _)) in (0_u32..).zip(files) {
        let (name, extension) = name.split_once('.').expect("a name with an extension");
        let id =
            ResId::new(ResRef::new(name).expect("short"), ResType::from_extension(extension).expect("a known type"));
        key.extend(StoredName::from(id.name).to_bytes());
        key.extend(id.kind.0.to_le_bytes());
        key.extend(number.to_le_bytes());
    }
    (key, bif)
}

/// A TGA picture of one colour.
pub fn tga(side: u8, [red, green, blue]: [u8; 3]) -> Vec<u8> {
    let header = [0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, side, 0, side, 0, 24, 0];
    [&header[..], &[blue, green, red].repeat(usize::from(side) * usize::from(side))].concat()
}

/// The two files of a model with a node of every kind. Its names are replaced: `("s_female02", "above")`.
pub fn model(names: &[(&str, &str)]) -> [Vec<u8>; 2] {
    let files = made_up::model(Game::K1);
    let mut mdl = files.mdl;
    for (old, new) in names {
        let mut found = false;
        for start in 0..mdl.len() - 32 {
            let field = &mut mdl[start..start + 32];
            if field.len() > old.len()
                && field[..old.len()].eq_ignore_ascii_case(old.as_bytes())
                && field[old.len()] == 0
            {
                field[..old.len()].fill(0);
                field[..new.len()].copy_from_slice(new.as_bytes());
                found = true;
            }
        }
        assert!(found, "the model has no {old}");
    }
    [mdl, files.mdx]
}

pub const RED: [u8; 3] = [255, 0, 0];
pub const BLUE: [u8; 3] = [0, 0, 255];

/// A game with the model `hero`, which moves like `above`, and the texture `wall` on both, which has the texture `shine` as
/// its environment.
pub fn small_scene(test: &str) -> TestInstall {
    let same = ["tar_wall01", "m01aa_01a_lm0", "fx_spark", "lens_flare1"].map(|texture| (texture, "wall"));
    let [mdl, mdx] =
        model(&[&same[..], &[("s_female02", "above"), ("v_chunk", "null"), ("plc_bench", "null")]].concat());
    let [above_mdl, above_mdx] =
        model(&[&same[..], &[("s_female02", "null"), ("v_chunk", "null"), ("plc_bench", "null")]].concat());
    let files = [
        ("hero.mdl", mdl),
        ("hero.mdx", mdx),
        ("above.mdl", above_mdl),
        ("above.mdx", above_mdx),
        ("wall.tga", tga(4, RED)),
        ("wall.txi", b"envmaptexture shine".to_vec()),
        ("shine.tga", tga(2, BLUE)),
    ];
    TestInstall::new(test, &files)
}

/// Waits until all is loaded.
pub fn finish(assets: &Assets) {
    assert!(assets.wait(Duration::from_secs(30)), "still loading: {assets:?}");
}
