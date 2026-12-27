//! The options of the player: what they change, and what stays of them.

use ke_formats::{ArchiveKind, ArchiveWriter, ErfStamp, ResId, ResType};
use ke_frame::Settings;

use super::*;

/// The first frame after the start with the main menu.
fn begin(folder: &Folder, install: PathBuf) -> Host {
    let mut host = start(folder, vec![install], |wanted| wanted.skips_intro = true);
    assert_eq!(after(&mut host, 6), showing(&["mainmenu"], None));
    host
}

fn change(host: &mut Host, change: impl FnOnce(&mut Settings)) {
    let mut settings = host.program.view().settings.clone();
    change(&mut settings);
    host.program.ask(ProgramCommand::ChangeSettings(Box::new(settings)));
    after(host, 2);
}

#[test]
fn the_options_of_the_original_are_taken_over_once_and_its_file_stays_as_it_is() {
    let folder = Folder::new("options");
    let install = folder.with_game(Game::K1);
    let file = install.join("swkotor.ini");
    let text = "[Graphics Options]\r\nGrass=0\r\nBrightness=80\r\n[Sound Options]\r\nMusic Volume=10\r\n";
    fs::write(&file, text).expect("the folder is writable");
    let mut host = begin(&folder, install.clone());
    let now = |host: &Host| {
        let Settings { graphics, sound, feedback, .. } = &host.program.view().settings;
        (graphics.grass, graphics.gamma, sound.music, feedback.interface_size)
    };
    assert_eq!(now(&host), (false, 80, 10, 100));
    change(&mut host, |settings| {
        (settings.graphics.grass, settings.sound.music, settings.feedback.interface_size) = (true, 30, 125);
    });
    assert_eq!(now(&host), (true, 80, 30, 125));

    // Another run of the program.
    drop(host);
    let host = begin(&folder, install);
    assert_eq!(now(&host), (true, 80, 30, 125), "the player's last word counts");
    assert_eq!(fs::read_to_string(file).expect("it is still there"), text);
}

#[test]
fn the_picture_follows_the_options_at_once() {
    let folder = Folder::new("brightness");
    let mut host = begin(&folder, folder.with_game(Game::K1));
    let mut seen = |gamma| {
        change(&mut host, |settings| settings.graphics.gamma = gamma);
        host.ask(|front| front.screens.seen().graphics.gamma).expect("the screens are here")
    };
    assert_eq!([seen(10), seen(90)], [10, 90]);
}

#[test]
fn the_look_is_an_option_and_tools_change_how_the_remaster_looks() {
    let folder = Folder::new("look");
    let install = folder.with_game(Game::K1);
    let is_remaster =
        |host: &mut Host| host.ask(|front| front.screens.seen().graphics.remaster).expect("they are here");
    let mut host = begin(&folder, install.clone());
    assert!(host.program.view().has_remaster, "the tests run in a checkout");
    assert!(!is_remaster(&mut host));
    change(&mut host, |settings| settings.graphics.remaster = true);
    assert!(is_remaster(&mut host));
    host.remaster.exposure = 1.5;
    after(&mut host, 1);
    assert_eq!(host.ask(|front| front.remaster.exposure).expect("they are here"), 1.5);
    drop(host);
    assert!(is_remaster(&mut begin(&folder, install.clone())), "in the next run, too");

    // The command line counts for one run.
    let folder = Folder::new("look for once");
    let mut host =
        start(&folder, vec![install.clone()], |wanted| (wanted.skips_intro, wanted.is_remaster) = (true, true));
    after(&mut host, 6);
    assert!(is_remaster(&mut host));
    drop(host);
    assert!(!is_remaster(&mut begin(&folder, install)));
}

#[test]
fn the_quality_of_the_textures_chooses_their_pack() {
    let folder = Folder::new("packs");
    let install = folder.with_game(Game::K1);
    let packs = install.join("TexturePacks");
    fs::create_dir(&packs).expect("the folder is writable");
    let name = ResRef::new("wall").expect("short");
    for (pack, content) in [("a", "high"), ("b", "medium"), ("c", "low")] {
        let mut erf = ArchiveWriter::new();
        erf.add(name, ResType::TPC, content.as_bytes());
        let file = packs.join(format!("swpc_tex_tp{pack}.erf"));
        fs::write(file, erf.into_erf(ArchiveKind::Erf, ErfStamp::default())).expect("the folder is writable");
    }
    let wall = |host: &mut Host| {
        let read = move |front: &mut Front| {
            let game = front.screens.seen().game.cloned().expect("a game is open");
            let layers = game.assets.layers();
            layers.game().read(ResId::new(name, ResType::TPC)).expect("it is there")
        };
        String::from_utf8(host.ask(read).expect("the screens are here")).expect("a word")
    };
    /// Another thread opens the pack.
    fn wait_for(host: &mut Host, wall: impl Fn(&mut Host) -> String, content: &str) {
        let deadline = soon();
        while wall(host) != content {
            assert!(!deadline.is_over(), "it is still {}", wall(host));
            after(host, 1);
        }
    }
    let mut host = begin(&folder, install.clone());
    assert_eq!(wall(&mut host), "high");
    change(&mut host, |settings| settings.graphics.texture_quality = 0);
    wait_for(&mut host, wall, "low");
    change(&mut host, |settings| settings.graphics.texture_quality = 1);
    wait_for(&mut host, wall, "medium");

    drop(host);
    let mut host = begin(&folder, install);
    wait_for(&mut host, wall, "medium");
}
