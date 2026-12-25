use std::path::PathBuf;
use std::{fmt, fs, io};

use crate::base_game::{BaseGame, Key, KeyBif, bif_places};
use crate::install::{archives, file_name, game_in, list};
use crate::storage::Storage;
use crate::{Archive, Game, Install, Language, ReadError, Sha256};

/// Everything that can be said about the folder of a game without starting it: for the player when something doesn't
/// work, for bug reports and for tools.
///
/// It opens every archive and hashes the program, which takes a few tenths of a second.
#[derive(Debug)]
pub struct Checkup {
    /// The folder.
    pub root: PathBuf,
    /// Which of the games it holds, if any.
    pub game: Option<Game>,
    /// The version, if it is the one this engine was written after.
    pub version: Option<&'static str>,
    /// The language of its texts.
    pub language: Option<Language>,
    /// What is missing, damaged or not as the game was shipped.
    pub findings: Vec<Finding>,
}

/// Something in the folder of a game that isn't as it should be.
#[derive(Debug)]
pub enum Finding {
    /// A file or folder of the game isn't there.
    Missing(String),
    /// A file can't be read.
    Damaged(ReadError),
    /// Something isn't as the game was shipped. Mods look like that, and it is usually fine.
    Changed(String),
}

/// The builds this engine was written after.
struct Build {
    version: &'static str,
    program: &'static str,
    program_hash: &'static str,
    /// The hash of `chitin.key`, for an install without the program.
    key_hash: &'static str,
}

impl Build {
    fn of(game: Game) -> Self {
        match game {
            Game::K1 => Self {
                version: "1.0.3",
                program: "swkotor.exe",
                program_hash: "0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6",
                key_hash: "2029ec1ee3f0e78a951320a7d9e3cfd0c21fc7ad6ec875e5de59a75f1c62df98",
            },
            Game::K2 => Self {
                version: "1.0.2",
                program: "swkotor2.exe",
                program_hash: "6a522e71631dcee93467bd2010f3b23d9145326e1e2e89305f13ab104dbbffef",
                key_hash: "47bea08efb5c582918fe2ff32fec845ce1cf604ce8bdd62f5b437004fb257412",
            },
        }
    }
}

impl Checkup {
    /// Checks the folder `root`.
    pub fn of(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let mut this = Self { root, game: None, version: None, language: None, findings: Vec::new() };
        match game_in(&this.root) {
            Ok(game) => this.game = game,
            Err(error) => this.fault(error),
        }
        if let Some(game) = this.game {
            this.check_build(&Build::of(game));
            this.check_base_game();
            this.check_texts(game);
            this.check_archives(game);
            this.check_added_files(game);
        }
        this
    }

    /// Whether the folder holds a game with all its files.
    pub fn is_whole(&self) -> bool {
        self.game.is_some() && self.findings.iter().all(|finding| matches!(finding, Finding::Changed(_)))
    }

    fn fault(&mut self, error: ReadError) {
        self.findings.push(match error {
            ReadError::File { path, cause } if cause.kind() == io::ErrorKind::NotFound => {
                let path = path.strip_prefix(&self.root).unwrap_or(&path);
                Finding::Missing(path.to_string_lossy().replace('\\', "/"))
            }
            error => Finding::Damaged(error),
        });
    }

    fn check_build(&mut self, build: &Build) {
        let hash = |file: &str| fs::read(self.root.join(file)).map(|bytes| Sha256::of(&bytes));
        let (file, hash, known) = match hash(build.program) {
            Ok(program) => (build.program, program, build.program_hash),
            // The program is never needed.
            Err(_) => match hash("chitin.key") {
                Ok(key) => ("chitin.key", key, build.key_hash),
                Err(_) => return,
            },
        };
        if hash.to_string() == known {
            self.version = Some(build.version);
        } else {
            self.findings
                .push(Finding::Changed(format!("{file} isn't that of version {}: SHA-256 {hash}", build.version)));
        }
    }

    fn check_base_game(&mut self) {
        let key = match Key::open(&self.root) {
            Ok(key) => key,
            Err(error) => return self.fault(error),
        };
        let mut readable = true;
        for KeyBif { name, size } in key.bifs {
            match Storage::open(&self.root.join(&name)).and_then(|bif| bif_places(&bif).map(|_| bif.length())) {
                Ok(length) if length != u64::from(size) => {
                    self.findings.push(Finding::Changed(format!("{name} has {length} bytes instead of {size}")));
                }
                Ok(_) => {}
                Err(error) => {
                    self.fault(error);
                    readable = false;
                }
            }
        }
        if readable && let Err(error) = BaseGame::open(&self.root) {
            self.fault(error);
        }
    }

    fn check_texts(&mut self, game: Game) {
        match Install::read_talk_table(&self.root, game) {
            Ok(table) => self.language = Some(table.language()),
            Err(error) => self.fault(error),
        }
    }

    fn check_archives(&mut self, game: Game) {
        for file in expected_files(game) {
            if !self.root.join(&file).exists() && !self.is_replaced(&file) {
                self.findings.push(Finding::Missing(file));
            }
        }
        match archives(&self.root, game) {
            Ok(archives) => {
                for archive in archives {
                    if let Err(error) = Archive::open(self.root.join(archive)) {
                        self.fault(error);
                    }
                }
            }
            Err(error) => self.fault(error),
        }
    }

    /// Whether a `.mod` file takes the place of this file of a module.
    fn is_replaced(&self, file: &str) -> bool {
        let module =
            ["_s.rim", "_dlg.erf", ".rim"].iter().find_map(|end| file.strip_prefix("modules/")?.strip_suffix(end));
        module.is_some_and(|module| self.root.join(format!("modules/{module}.mod")).exists())
    }

    fn check_added_files(&mut self, game: Game) {
        let known = expected_files(game);
        for (folder, of_the_game) in [("Override", if game == Game::K2 { K2_OVERRIDE } else { "" }), ("modules", "")] {
            let files = match list(&self.root.join(folder)) {
                Ok(files) => files,
                Err(error) => return self.fault(error),
            };
            let mut added: Vec<String> = files.iter().map(|path| file_name(path).to_lowercase()).collect();
            added.retain(|name| {
                !of_the_game.split(' ').any(|file| file == name) && !known.contains(&format!("{folder}/{name}"))
            });
            added.sort_unstable();
            if let Some((first, more)) = added.split_first() {
                let more = if more.is_empty() { String::new() } else { format!(" and {} more", more.len()) };
                self.findings
                    .push(Finding::Changed(format!("{folder} has files that aren't from the game: {first}{more}")));
            }
        }
    }
}

/// Whether a file came with the game, by its path in the install. Changes inside a file don't show.
pub(crate) fn is_shipped(game: Game, place: &str) -> bool {
    let place = place.to_ascii_lowercase();
    match place.split_once('/') {
        Some(("override", file)) => game == Game::K2 && K2_OVERRIDE.split(' ').any(|known| known == file),
        Some(("modules" | "lips", _)) | None => {
            expected_files(game).iter().any(|known| known.eq_ignore_ascii_case(&place))
        }
        // Folders of mods outside of the install.
        Some(("mods", _)) => false,
        _ => true,
    }
}

/// The files a complete install has besides the BIF files, which `chitin.key` lists.
fn expected_files(game: Game) -> Vec<String> {
    let (modules, others) = match game {
        Game::K1 => (K1_MODULES, "patch.erf rims/global.rim rims/mainmenu.rim rims/chargen.rim streamwaves"),
        Game::K2 => (K2_MODULES, "streamvoice"),
    };
    let both = "lips/localization.mod TexturePacks/swpc_tex_gui.erf TexturePacks/swpc_tex_tpa.erf \
                TexturePacks/swpc_tex_tpb.erf TexturePacks/swpc_tex_tpc.erf movies streammusic streamsounds";
    let mut files: Vec<String> = both.split(' ').chain(others.split(' ')).map(str::to_owned).collect();
    for module in modules.split(' ') {
        files.extend([format!("modules/{module}.rim"), format!("modules/{module}_s.rim")]);
        if game == Game::K2 {
            files.push(format!("modules/{module}_dlg.erf"));
        }
        if !K2_WITHOUT_LIPS.split(' ').any(|silent| silent == module) {
            files.push(format!("lips/{module}_loc.mod"));
        }
    }
    files
}

impl fmt::Display for Checkup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.root.display())?;
        match self.game {
            Some(game) => write!(f, "{game}, {}", self.version.unwrap_or("unknown version"))?,
            None => write!(f, "no Knights of the Old Republic")?,
        }
        if let Some(language) = self.language {
            write!(f, ", {language}")?;
        }
        self.findings.iter().try_for_each(|finding| write!(f, "\n  {finding}"))
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(file) => write!(f, "missing: {file}"),
            Self::Damaged(error) => write!(f, "damaged: {error}"),
            Self::Changed(what) => write!(f, "changed: {what}"),
        }
    }
}

/// The modules of K1.
const K1_MODULES: &str = "\
    danm13 danm14aa danm14ab danm14ac danm14ad danm14ae danm15 danm16 ebo_m12aa ebo_m40aa ebo_m40ad ebo_m41aa \
    ebo_m46ab end_m01aa end_m01ab kas_m22aa kas_m22ab kas_m23aa kas_m23ab kas_m23ac kas_m23ad kas_m24aa kas_m25aa \
    korr_m33aa korr_m33ab korr_m34aa korr_m35aa korr_m36aa korr_m37aa korr_m38aa korr_m38ab korr_m39aa lev_m40aa \
    lev_m40ab lev_m40ac lev_m40ad liv_m99aa m12ab manm26aa manm26ab manm26ac manm26ad manm26ae manm26mg manm27aa \
    manm28aa manm28ab manm28ac manm28ad sta_m45aa sta_m45ab sta_m45ac sta_m45ad stunt_00 stunt_03a stunt_06 \
    stunt_07 stunt_12 stunt_14 stunt_16 stunt_18 stunt_19 stunt_31b stunt_34 stunt_35 stunt_42 stunt_44 stunt_50a \
    stunt_51a stunt_54a stunt_55a stunt_56a stunt_57 tar_m02aa tar_m02ab tar_m02ac tar_m02ad tar_m02ae tar_m02af \
    tar_m03aa tar_m03ab tar_m03ad tar_m03ae tar_m03af tar_m03mg tar_m04aa tar_m05aa tar_m05ab tar_m08aa tar_m09aa \
    tar_m09ab tar_m10aa tar_m10ab tar_m10ac tar_m11aa tar_m11ab tat_m17aa tat_m17ab tat_m17ac tat_m17ad tat_m17ae \
    tat_m17af tat_m17ag tat_m17mg tat_m18aa tat_m18ab tat_m18ac tat_m20aa unk_m41aa unk_m41ab unk_m41ac unk_m41ad \
    unk_m42aa unk_m43aa unk_m44aa unk_m44ab unk_m44ac";

/// The modules of K2.
const K2_MODULES: &str = "\
    001ebo 002ebo 003ebo 004ebo 005ebo 006ebo 007ebo 101per 102per 103per 104per 105per 106per 107per 151har \
    152har 153har 154har 201tel 202tel 203tel 204tel 205tel 207tel 208tel 209tel 211tel 220tel 221tel 222tel \
    231tel 232tel 233tel 261tel 262tel 301nar 302nar 303nar 304nar 305nar 306nar 351nar 352nar 371nar 401dxn \
    402dxn 403dxn 404dxn 410dxn 411dxn 421dxn 501ond 502ond 503ond 504ond 505ond 506ond 510ond 511ond 512ond \
    601dan 602dan 603dan 604dan 605dan 610dan 650dan 701kor 702kor 710kor 711kor 851nih 852nih 853nih 901mal \
    902mal 903mal 904mal 905mal 906mal 907mal 950cor";

/// The modules of K2 in which nobody speaks.
const K2_WITHOUT_LIPS: &str = "154har 211tel 371nar 421dxn 505ond 510ond";

/// The loose files that K2 is shipped with.
const K2_OVERRIDE: &str = "\
    cntrl_ps3_eng.tga cntrl_ps3_fre.tga cntrl_ps3_ger.tga cntrl_ps3_ita.tga cntrl_ps3_spa.tga cntrl_xb360_eng.tga \
    cntrl_xb360_fre.tga cntrl_xb360_ger.tga cntrl_xb360_ita.tga cntrl_xb360_spa.tga cus_button_a.tga \
    cus_button_aps.tga cus_button_b.tga cus_button_bps.tga cus_button_x.tga cus_button_xps.tga cus_button_y.tga \
    cus_button_yps.tga cus_gpad_bg.tga cus_gpad_fper.tga cus_gpad_fper2.tga cus_gpad_gen.tga cus_gpad_gen2.tga \
    cus_gpad_hand.tga cus_gpad_hand2.tga cus_gpad_help.tga cus_gpad_help2.tga cus_gpad_map.tga cus_gpad_map2.tga \
    cus_gpad_save.tga cus_gpad_save2.tga cus_gpad_solo.tga cus_gpad_solo2.tga cus_gpad_solox.tga \
    cus_gpad_solox2.tga cus_gpad_ste.tga cus_gpad_ste2.tga cus_gpad_ste3.tga custom.txt custpnl_p.gui \
    d2xfnt_d16x16b.tga d2xfont16x16b.tga d2xfont16x16b_ps.tga d3xfnt_d16x16b.tga d3xfont16x16b.tga \
    d3xfont16x16b_ps.tga diafnt16x16b_ps.tga dialogfont16x16b.tga equip_p.gui fx_step_splash.mdl gamepad.txt \
    gui_scroll.wav handmaiden.dlg lbl_miscroll_open_f.tga lbl_miscroll_open_f2.tga mainmenu8x6_p.gui \
    optgraphics_p.gui saveload_p.gui v_damagetat.mdl w_rockpoisn.mdl";
