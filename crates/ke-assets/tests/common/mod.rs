//! Made-up installs with made-up content.

#![allow(dead_code, reason = "every test program uses another part of this")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use ke_assets::{Assets, Layers, Options};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::model::made_up;
use ke_formats::{ArchiveWriter, Game, Install, ResId, ResRef, ResType, RimLayout, StoredName};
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

/// A game with the module `scene`: a room with a door, a box, a pouch on the ground, a person with a robe and a blade, a
/// beast that comes later, and somebody who rides through it. Of the models only that of the room, the person and the blade
/// exist, of the textures only that of the robe.
pub fn module_scene(test: &str) -> TestInstall {
    let same = ["tar_wall01", "m01aa_01a_lm0", "fx_spark", "lens_flare1"].map(|texture| (texture, "cloth01"));
    let none = ["s_female02", "v_chunk", "plc_bench"].map(|model| (model, "null"));
    let [mdl, mdx] = model(&[&same[..], &none].concat());
    let models = ["hero", "room_a", "w_blade_002"]
        .map(|name| [(format!("{name}.mdl"), mdl.clone()), (format!("{name}.mdx"), mdx.clone())]);
    let table = |text: &str| format!("2DA V2.0\n\n{text}\n").into_bytes();
    let number = |label, number| (label, Value::U8(number));
    let named = |label, name: &str| (label, Value::ResRef(name.into()));
    let list = |label, id, fields: &[(&str, Value)]| (label, Value::List(vec![structure(id, fields)]));
    let person = Value::List(vec![
        structure(2, &[named("EquippedRes", "robe")]),
        structure(16, &[named("EquippedRes", "blade")]),
    ]);
    let others = [
        (
            "appearance.2da",
            table(
                "modeltype race racetex modela texa modelb texb normalhead\n\
                 0 B none none bare skin hero cloth 1\n1 S beast fur bare skin hero cloth 1",
            ),
        ),
        ("heads.2da", table("head\n0 head_other\n1 head_a")),
        (
            "baseitems.2da",
            table("itemclass defaultmodel bodyvar\n0 cl i_null B\n1 w_blade i_null A\n2 pouch w_pouch A"),
        ),
        ("placeables.2da", table("modelname\n0 plc_box")),
        ("genericdoors.2da", table("modelname\n0 dor_a")),
        ("person.utc", gff(&[("Appearance_Type", Value::U16(0)), ("Equip_ItemList", person)])),
        ("beast.utc", gff(&[("Appearance_Type", Value::U16(1))])),
        ("ambush.ute", gff(&[list("CreatureList", 0, &[named("ResRef", "beast")])])),
        ("robe.uti", gff(&[("BaseItem", Value::I32(0)), number("TextureVar", 7)])),
        ("blade.uti", gff(&[("BaseItem", Value::I32(1)), number("ModelVariation", 2)])),
        ("pouch.uti", gff(&[("BaseItem", Value::I32(2)), number("ModelVariation", 1)])),
        ("gate.utd", gff(&[number("GenericType", 0)])),
        ("box.utp", gff(&[("Appearance", Value::U32(0))])),
        ("cloth01.tga", tga(4, RED)),
    ];
    let models = models.iter().flatten().map(|(name, bytes)| (name.as_str(), bytes.clone()));
    let install = TestInstall::new(test, &models.chain(others).collect::<Vec<_>>());

    let gun = [named("Gun_Model", "gun"), ("Bullet", Value::Struct(structure(0, &[named("Bullet_Model", "bolt")])))];
    let rider = [list("Models", 0, &[named("Model", "bike")]), list("Gun_Banks", 0, &gun)];
    let area = [
        named("DefaultEnvMap", "sky"),
        named("Grass_TexName", "grass"),
        ("Grass_Density", Value::F32(1.0)),
        ("MiniGame", Value::Struct(structure(0, &[("Player", Value::Struct(structure(0, &rider)))]))),
    ];
    let placed = |label, id, template| list(label, id, &[named("TemplateResRef", template)]);
    let content = [
        number("UseTemplates", 1),
        placed("Creature List", 4, "person"),
        placed("Encounter List", 7, "ambush"),
        placed("Door List", 8, "gate"),
        placed("Placeable List", 9, "box"),
        placed("List", 0, "pouch"),
    ];
    let layout = "beginlayout\nroomcount 2\nroom_a 0 0 0\nno_room 0 0 0\ntrackcount 0\nobstaclecount 0\ndonelayout\n";
    let mut module = ArchiveWriter::new();
    let mut add = |name, kind, bytes: &[u8]| module.add(ResRef::new(name).expect("short"), kind, bytes);
    add("module", ResType::IFO, &gff(&[list("Mod_Area_list", 6, &[named("Area_Name", "yard")])]));
    add("yard", ResType::ARE, &gff(&area));
    add("yard", ResType::GIT, &gff(&content));
    add("yard", ResType::LYT, layout.as_bytes());
    install.write("modules/scene.rim", &module.into_rim(RimLayout::Spaced));
    install
}

fn structure(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    fields.iter().for_each(|(label, value)| structure.set(label, value.clone()));
    structure
}

fn gff(fields: &[(&str, Value)]) -> Vec<u8> {
    Gff::new(*b"GFF ", structure(0, fields)).write()
}

/// Waits until all is loaded.
pub fn finish(assets: &Assets) {
    assert!(assets.wait(Duration::from_secs(30)), "still loading: {assets:?}");
}
