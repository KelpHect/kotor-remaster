use std::sync::Arc;

use ke_formats::Game;
use ke_frame::{Activity, MouseSettings, ProgramCommand, Settings};

use crate::front::{KeyMapping, Resolution};
use crate::{Adjust, Both, Direction, Look, Placement, Row, RowLook, Screen, Ui};

/// A page of the options. All of them work the same way and differ only in which control shows which setting.
#[derive(Debug)]
pub struct Options {
    page: &'static Page,
    /// The explanation on show. It stays until a control with another one is lit.
    help: Text,
    /// The settings while the page can still be left without a change.
    draft: Option<Settings>,
}

/// Finds a setting.
type Setting<T> = fn(&mut Settings) -> &mut T;

/// Something for each of some controls, which are named by their tags. Those that only one of the games has are left out in
/// the other.
type Tagged<T> = &'static [(&'static str, T)];

/// A text by its place in the table of all texts.
type Text = Both<u32>;

const fn same(text: u32) -> Text {
    Both(text, text)
}

/// What a page of the options consists of: which control shows which setting.
#[derive(Debug)]
struct Page {
    look: Look,
    /// The list for the explanations.
    help_list: &'static str,
    /// What a control explains when it is lit.
    help: Tagged<Text>,
    checks: Tagged<Setting<bool>>,
    sliders: Tagged<Setting<u8>>,
    choices: &'static [Choice],
    /// Checks in a list.
    rows: &'static [CheckRow],
    pages: Tagged<fn(&mut Ui)>,
    /// Gives the settings of the page the values that the original's button goes to (K1 0x0061d4e0 to 0x0061d9d0, K2
    /// 0x007bbad0).
    reset: fn(&mut Settings, Game),
    /// Whether changes count only when the page is left with its first button, and are dropped by the other.
    is_draft: bool,
    /// Controls of K2's layout that its program never shows.
    unused_in_k2: &'static [&'static str],
}

/// A setting with a few values that have names.
#[derive(Debug)]
struct Choice {
    /// The buttons to the value before, for the value itself, and to the next.
    tags: [&'static str; 3],
    values: &'static [(u8, Text)],
    setting: Setting<u8>,
}

/// A check in the list of a page. One without a name isn't there in this game.
#[derive(Debug)]
struct CheckRow {
    name: Text,
    help: Text,
    setting: Setting<bool>,
}

const LIST: &str = "LB_OPTIONS";

/// The only option that the makers of K2's newest version have added. Its words are in a file of their own, `custom.txt`.
const FORCE_SPEED: Text = same(0);
const FORCE_SPEED_HELP: &str = "ON: The world blurs as long as Force Speed is at work.\n\nOFF: It stays sharp.";

/// An option of ours. No table has its words.
const REMASTER: Text = same(u32::MAX);
const REMASTER_NAME: &str = "Remaster";
const REMASTER_HELP: &str =
    "ON: The world has new light, shadows, materials and water.\n\nOFF: It looks as it always did.";
const REMASTER_CHECK: &str = "CB_REMASTER";

/// Another one.
const SIZE: Text = same(u32::MAX - 1);
const INTERFACE_SIZE: &str = "Interface Size";
const SIZE_HELP: &str = "How large everything on the display is.\n\n100% is the usual size. A display shows no more than fits \
                         on it, and no letters that are too small to read.";

/// The row for the samples of an edge. In the Remaster it is about the size of the drawing.
const SAMPLES: [&str; 3] = ["BTN_ANTIALIASLEFT", "BTN_ANTIALIAS", "BTN_ANTIALIASRIGHT"];
const SAMPLES_HELP: Text = Both(47971, 48713);
/// In the order of the numbers in the setting.
const DRAWING_SIZES: [&str; 5] = ["Automatic Size", "Full Size", "Quality", "Balanced", "Performance"];
const DRAWING_SIZE_HELP: &str = "How large the Remaster draws the world before it fills the display.\n\n\
    Automatic Size: as large as the graphics card manages at 60 pictures a second\n\n\
    Full Size: as large as the display\n\nQuality: two thirds of its width and height\n\n\
    Balanced: a little more than half\n\nPerformance: half";

impl Options {
    /// The page that leads to the others.
    pub fn main() -> Self {
        Self::page(&MAIN)
    }

    /// How the game plays.
    pub fn gameplay() -> Self {
        Self::page(&GAMEPLAY)
    }

    /// What the interface tells the player.
    pub fn feedback() -> Self {
        Self::page(&FEEDBACK)
    }

    /// When the game pauses by itself.
    pub fn auto_pause() -> Self {
        Self::page(&AUTO_PAUSE)
    }

    /// The picture.
    pub fn graphics() -> Self {
        Self::page(&GRAPHICS)
    }

    /// The sound.
    pub fn sound() -> Self {
        Self::page(&SOUND)
    }

    fn page(page: &'static Page) -> Self {
        Self { page, help: same(0), draft: None }
    }
}

impl Screen for Options {
    fn look(&self) -> Look {
        self.page.look
    }

    fn adjust(&self, layout: &mut Adjust) {
        // K1 0x006e3e80 moves the buttons of the main page after loading them. K2 (0x007d23e0) doesn't. Both let their
        // frames pulse.
        if self.page.look.layout == MAIN.look.layout {
            for (button, _) in MAIN.pages {
                layout.move_by(button, layout.of_game(Both([0, 20], [0, 0])));
                layout.pulse_frame(button);
            }
        }
        if self.page.look.layout == GRAPHICS.look.layout {
            // Below the other checks. The layouts have room there.
            let row = layout.of_game(Both(["CB_SHADOWS", "CB_GRASS"], ["CB_GRASS", "CB_FORCESPEED"]));
            layout.go_on(row, REMASTER_CHECK);
            let next = layout.of_game(Both("BTN_ADVANCED", RESOLUTION));
            for [above, below] in [[row[1], REMASTER_CHECK], [REMASTER_CHECK, next]] {
                layout.connect(above, Direction::Down, below);
                layout.connect(below, Direction::Up, above);
            }
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let page = self.page;
        let entered = ui.entered().and_then(|entered| page.help.iter().find(|(tag, _)| *tag == entered));
        if let Some((_, help)) = entered {
            self.help = *help;
        }

        let old = self.draft.take().unwrap_or_else(|| ui.program.settings.clone());
        let mut new = old.clone();
        for (tag, setting) in page.checks.iter().filter(|(tag, _)| ui.has(tag)).collect::<Vec<_>>() {
            let setting = setting(&mut new);
            *setting = ui.check(tag, *setting).unwrap_or(*setting);
        }
        for (tag, setting) in page.sliders {
            let setting = setting(&mut new);
            *setting = ui.slider(tag, i32::from(*setting)).map_or(*setting, |value| value as u8);
        }
        let is_remaster = ui.program.has_remaster && new.graphics.remaster;
        for Choice { tags, values, setting } in page.choices {
            if is_remaster && *tags == SAMPLES {
                // The Remaster smooths its edges in another way.
                let size = &mut new.graphics.drawing_size;
                let names = DRAWING_SIZES.map(Arc::from);
                let value = ui.choice(*tags, &names, usize::from(*size));
                *size = value.map_or(*size, |value| value as u8);
                continue;
            }
            let setting = setting(&mut new);
            let value = values.iter().position(|(value, _)| value == setting).unwrap_or(0);
            let names: Vec<Arc<str>> = values.iter().map(|(_, name)| ui.string(*name)).collect();
            if let Some(value) = ui.choice(*tags, &names, value) {
                *setting = values[value].0;
            }
        }
        if !page.rows.is_empty() {
            let checks: Vec<&CheckRow> = page.rows.iter().filter(|row| ui.of_game(row.name) != 0).collect();
            let mut row = |check: &&CheckRow| {
                let row = Row::new(&*ui.string(check.name)).looking(RowLook::Check);
                Row { on: *(check.setting)(&mut new), ..row }
            };
            let mut rows: Vec<Row> = checks.iter().map(&mut row).collect();
            let size = Row::new(format!("{INTERFACE_SIZE}: {}%", old.feedback.interface_size));
            rows.push(size.looking(RowLook::Choice));
            if let Some(row) = ui.list(LIST, &rows) {
                match checks.get(row) {
                    Some(check) => {
                        let setting = (check.setting)(&mut new);
                        *setting = !*setting;
                    }
                    None => new.feedback.interface_size = ui.next_size(old.feedback.interface_size),
                }
            }
            if let Some(row) = ui.chosen(LIST) {
                self.help = checks.get(row).map_or(SIZE, |check| check.help);
            }
        }
        let help = match self.help {
            FORCE_SPEED => FORCE_SPEED_HELP.into(),
            REMASTER => REMASTER_HELP.into(),
            SIZE => SIZE_HELP.into(),
            SAMPLES_HELP if is_remaster => DRAWING_SIZE_HELP.into(),
            text => ui.string(text),
        };
        ui.description(page.help_list, &*help);
        for tag in ui.of_game(Both(&[][..], page.unused_in_k2)) {
            ui.hide(tag);
        }
        if page.look.layout == GRAPHICS.look.layout {
            if keeps_size(ui) {
                ui.dim(RESOLUTION);
            }
            ui.text(REMASTER_CHECK, REMASTER_NAME);
            if !ui.program.has_remaster {
                ui.hide(REMASTER_CHECK);
            }
        }
        for (button, open) in page.pages {
            if ui.pressed(button) {
                open(ui);
            }
        }

        if page.look.layout != MAIN.look.layout && ui.pressed("BTN_DEFAULT") {
            (page.reset)(&mut new, ui.of_game(Both(Game::K1, Game::K2)));
        }
        if page.is_draft && ui.pressed("BTN_CANCEL") {
            ui.close();
            return;
        }
        let is_leaving = ui.goes_back("BTN_BACK");
        if is_leaving {
            ui.close();
        }
        if page.is_draft && !is_leaving {
            self.draft = Some(new);
        } else if new != ui.program.settings {
            ui.send(ProgramCommand::ChangeSettings(Box::new(new)));
        }
    }
}

const NOTHING: Page = Page {
    look: Look {
        layout: "",
        first: "",
        unused: &[],
        fleeting: &["BTN_BACK", "BTN_DEFAULT"],
        boxes: None,
        backdrop: Some("back"),
        placement: Placement::Middle,
        parts: &[],
        is_passive: false,
        is_beside: false,
        takes_keys: false,
        takes_tab: Both(false, false),
        stops_game: false,
    },
    help_list: "LB_DESC",
    help: &[],
    checks: &[],
    sliders: &[],
    choices: &[],
    rows: &[],
    pages: &[],
    reset: |_, _| {},
    is_draft: false,
    unused_in_k2: &[],
};

/// K1 0x006e3e80, K2 0x007d23e0.
static MAIN: Page = Page {
    look: Look { layout: "optionsmain", first: "BTN_GAMEPLAY", fleeting: &["BTN_BACK"], ..NOTHING.look },
    help: &[
        ("BTN_GAMEPLAY", Both(48006, 42273)),
        ("BTN_FEEDBACK", Both(48537, 136314)),
        ("BTN_AUTOPAUSE", Both(48572, 42275)),
        ("BTN_GRAPHICS", Both(48010, 48687)),
        ("BTN_SOUND", Both(48012, 48688)),
    ],
    pages: &[
        ("BTN_GAMEPLAY", |ui| ui.open(Options::gameplay())),
        ("BTN_FEEDBACK", |ui| ui.open(Options::feedback())),
        ("BTN_AUTOPAUSE", |ui| ui.open(Options::auto_pause())),
        ("BTN_GRAPHICS", |ui| ui.open(Options::graphics())),
        ("BTN_SOUND", |ui| ui.open(Options::sound())),
    ],
    ..NOTHING
};

/// K1 0x006e69a0, K2 0x008df930.
static GAMEPLAY: Page = Page {
    look: Look {
        layout: "optgameplay",
        first: "BTN_DIFFICULTY",
        fleeting: &["BTN_DIFFLEFT", "BTN_DIFFRIGHT", "BTN_KEYMAP", "BTN_MOUSE", "BTN_BACK", "BTN_DEFAULT"],
        ..NOTHING.look
    },
    help: &[
        ("BTN_DIFFICULTY", same(42265)),
        ("CB_LEVELUP", same(42266)),
        ("CB_INVERTCAM", Both(48014, 48697)),
        ("CB_AUTOSAVE", same(38038)),
        ("CB_REVERSE", Both(48213, 48699)),
        ("CB_REVERSE_INGAME", same(106490)),
        ("CB_DISABLEMOVE", same(42484)),
    ],
    checks: &[
        ("CB_LEVELUP", |settings| &mut settings.gameplay.auto_level_up),
        ("CB_INVERTCAM", |settings| &mut settings.gameplay.mouse_look),
        ("CB_AUTOSAVE", |settings| &mut settings.gameplay.auto_save),
        ("CB_REVERSE", |settings| &mut settings.gameplay.reverse_minigames),
        ("CB_REVERSE_INGAME", |settings| &mut settings.gameplay.reverse_view),
        ("CB_DISABLEMOVE", |settings| &mut settings.gameplay.movement_in_combat),
    ],
    choices: &[Choice {
        tags: ["BTN_DIFFLEFT", "BTN_DIFFICULTY", "BTN_DIFFRIGHT"],
        // The names in difficultyopt.2da.
        values: &[(0, same(42335)), (1, same(42336)), (2, same(42337))],
        setting: |settings| &mut settings.gameplay.difficulty,
    }],
    pages: &[("BTN_KEYMAP", |ui| ui.open(KeyMapping::default())), ("BTN_MOUSE", |ui| ui.open(Options::page(&MOUSE)))],
    reset: |settings, _| settings.gameplay = Default::default(),
    ..NOTHING
};

/// K1 0x006e2a70, 0x006e1300; K2 0x007d31d0, 0x007d3750.
static FEEDBACK: Page = Page {
    look: Look { layout: "optfeedback", first: LIST, ..NOTHING.look },
    rows: &[
        CheckRow { name: same(42279), help: same(42286), setting: |settings| &mut settings.feedback.hide_unequippable },
        CheckRow { name: same(42280), help: same(42287), setting: |settings| &mut settings.feedback.tutorials },
        CheckRow { name: same(42281), help: same(42288), setting: |settings| &mut settings.feedback.subtitles },
        CheckRow { name: same(42283), help: same(42289), setting: |settings| &mut settings.feedback.mini_map },
        CheckRow { name: same(42285), help: same(42291), setting: |settings| &mut settings.feedback.floating_numbers },
        CheckRow { name: same(42450), help: same(42451), setting: |settings| &mut settings.feedback.status_summary },
        CheckRow {
            name: Both(49061, 48693),
            help: Both(49065, 48700),
            setting: |settings| &mut settings.feedback.hide_quick_menu,
        },
        CheckRow { name: Both(49062, 0), help: Both(49066, 0), setting: |settings| &mut settings.feedback.small_font },
        CheckRow {
            name: Both(49115, 48696),
            help: Both(49114, 48703),
            setting: |settings| &mut settings.feedback.tooltips,
        },
    ],
    reset: |settings, _| settings.feedback = Default::default(),
    ..NOTHING
};

/// K1 0x006e76a0, K2 0x008e1810.
static AUTO_PAUSE: Page = Page {
    look: Look { layout: "optautopause", first: "CB_ENDROUND", ..NOTHING.look },
    help_list: "LB_DETAILS",
    help: &[
        ("CB_ENDROUND", same(42445)),
        ("CB_ENEMYSIGHTED", same(42446)),
        ("CB_MINESIGHTED", Both(49117, 48704)),
        ("CB_PARTYKILLED", same(42447)),
        ("CB_ACTIONMENU", Both(48416, 48705)),
        ("CB_TRIGGERS", Both(48214, 48706)),
    ],
    checks: &[
        ("CB_ENDROUND", |settings| &mut settings.auto_pause.end_of_round),
        ("CB_ENEMYSIGHTED", |settings| &mut settings.auto_pause.enemy_sighted),
        ("CB_MINESIGHTED", |settings| &mut settings.auto_pause.mine_sighted),
        ("CB_PARTYKILLED", |settings| &mut settings.auto_pause.party_killed),
        ("CB_ACTIONMENU", |settings| &mut settings.auto_pause.action_menu),
        ("CB_TRIGGERS", |settings| &mut settings.auto_pause.new_target),
    ],
    reset: |settings, _| settings.auto_pause = Default::default(),
    ..NOTHING
};

const RESOLUTION: &str = "BTN_RESOLUTION";
/// K2: what the player reads who wants another size during a game.
const ONLY_IN_MAIN_MENU: u32 = 115_761;

/// Whether the size of the picture has to stay as it is, which K2 wants during a game (0x007d4620).
fn keeps_size(ui: &Ui) -> bool {
    ui.game() == Game::K2 && ui.program.activity == Activity::Playing
}

/// K1 0x006e1660, K2 0x007d5d50.
fn choose_size(ui: &mut Ui) {
    if keeps_size(ui) {
        let text = ui.string(ONLY_IN_MAIN_MENU);
        ui.tell(text);
    } else {
        ui.open(Resolution);
    }
}

/// K1 0x006e2e70, K2 0x007d4620.
static GRAPHICS: Page = Page {
    look: Look {
        layout: "optgraphics",
        first: "SLI_GAMMA",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_ADVANCED"],
        ..NOTHING.look
    },
    help: &[
        ("SLI_GAMMA", same(42310)),
        ("BTN_RESOLUTION", Both(47967, 48707)),
        ("CB_SHADOWS", Both(47951, 48708)),
        ("CB_GRASS", Both(47955, 48709)),
        ("CB_FORCESPEED", FORCE_SPEED),
        (REMASTER_CHECK, REMASTER),
    ],
    checks: &[
        ("CB_SHADOWS", |settings| &mut settings.graphics.shadows),
        ("CB_GRASS", |settings| &mut settings.graphics.grass),
        ("CB_FORCESPEED", |settings| &mut settings.graphics.force_speed_blur),
        (REMASTER_CHECK, |settings| &mut settings.graphics.remaster),
    ],
    sliders: &[("SLI_GAMMA", |settings| &mut settings.graphics.gamma)],
    pages: &[(RESOLUTION, choose_size), ("BTN_ADVANCED", |ui| ui.open(Options::page(&GRAPHICS_ADVANCED)))],
    reset: |settings, _| {
        let first = Settings::default().graphics;
        let graphics = &mut settings.graphics;
        (graphics.gamma, graphics.shadows, graphics.grass) = (first.gamma, first.shadows, first.grass);
        (graphics.force_speed_blur, graphics.remaster) = (first.force_speed_blur, first.remaster);
    },
    ..NOTHING
};

/// K1 0x006e16e0, K2 0x007d6170.
static GRAPHICS_ADVANCED: Page = Page {
    look: Look {
        layout: "optgraphicsadv",
        first: "BTN_ANTIALIAS",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"],
        ..NOTHING.look
    },
    help: &[
        ("BTN_ANTIALIAS", SAMPLES_HELP),
        ("BTN_ANTIALIASLEFT", SAMPLES_HELP),
        ("BTN_ANTIALIASRIGHT", SAMPLES_HELP),
        ("BTN_TEXQUAL", Both(47965, 48712)),
        ("BTN_TEXQUALLEFT", Both(47965, 48712)),
        ("BTN_TEXQUALRIGHT", Both(47965, 48712)),
        ("CB_FRAMEBUFF", Both(47957, 48714)),
        ("BTN_ANISOTROPY", Both(47961, 48715)),
        ("BTN_ANISOTROPYLEFT", Both(47961, 48715)),
        ("BTN_ANISOTROPYRIGHT", Both(47961, 48715)),
        ("CB_SOFTSHADOWS", Both(47953, 48711)),
        ("CB_VSYNC", Both(47969, 48716)),
    ],
    checks: &[
        ("CB_FRAMEBUFF", |settings| &mut settings.graphics.frame_buffer_effects),
        ("CB_SOFTSHADOWS", |settings| &mut settings.graphics.soft_shadows),
        ("CB_VSYNC", |settings| &mut settings.graphics.vertical_sync),
    ],
    choices: &[
        Choice {
            tags: SAMPLES,
            values: &[
                (0, Both(47996, 48738)),
                (2, Both(47997, 48739)),
                (4, Both(47999, 48741)),
                // The original also has 6, and leaves out what the card can't do. No card can do that with Direct3D 12.
                (8, Both(49125, 48745)),
            ],
            setting: |settings| &mut settings.graphics.antialiasing,
        },
        Choice {
            tags: ["BTN_TEXQUALLEFT", "BTN_TEXQUAL", "BTN_TEXQUALRIGHT"],
            // The names in texpacks.2da.
            values: &[(0, Both(48003, 48617)), (1, Both(48004, 48618)), (2, Both(48005, 48619))],
            setting: |settings| &mut settings.graphics.texture_quality,
        },
        Choice {
            tags: ["BTN_ANISOTROPYLEFT", "BTN_ANISOTROPY", "BTN_ANISOTROPYRIGHT"],
            values: &[
                (1, Both(49079, 49002)),
                (2, Both(49080, 49003)),
                (4, Both(49081, 49004)),
                (8, Both(49082, 49005)),
                (16, Both(49083, 49006)),
            ],
            setting: |settings| &mut settings.graphics.anisotropy,
        },
    ],
    reset: |settings, game| {
        let first = Settings::default().graphics;
        let graphics = &mut settings.graphics;
        graphics.frame_buffer_effects = first.frame_buffer_effects;
        graphics.soft_shadows = true;
        graphics.vertical_sync = Both(false, true).of(game);
        graphics.drawing_size = first.drawing_size;
        (graphics.antialiasing, graphics.anisotropy, graphics.texture_quality) = Both((0, 1, 0), (4, 4, 2)).of(game);
    },
    is_draft: true,
    ..NOTHING
};

/// K1 0x006e3550, K2 0x007d9800.
static SOUND: Page = Page {
    look: Look { layout: "optsound", first: "SLI_MUSIC", ..NOTHING.look },
    help: &[("SLI_MUSIC", same(42311)), ("SLI_VO", same(42312)), ("SLI_FX", same(42313)), ("SLI_MOVIE", same(47921))],
    sliders: &[
        ("SLI_MUSIC", |settings| &mut settings.sound.music),
        ("SLI_VO", |settings| &mut settings.sound.voices),
        ("SLI_FX", |settings| &mut settings.sound.effects),
        ("SLI_MOVIE", |settings| &mut settings.sound.movies),
    ],
    pages: &[("BTN_ADVANCED", |ui| ui.open(Options::page(&SOUND_ADVANCED)))],
    reset: |settings, game| {
        let sound = &mut settings.sound;
        (sound.music, sound.voices, sound.effects) = (85, 85, 85);
        sound.movies = Both(100, 85).of(game);
    },
    unused_in_k2: &["BTN_ADVANCED"],
    ..NOTHING
};

/// K1 0x006e20a0, 0x006ddd70; K2 0x007dacb0.
static SOUND_ADVANCED: Page = Page {
    look: Look {
        layout: "optsoundadv",
        first: "CB_FORCESOFTWARE",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"],
        ..NOTHING.look
    },
    help: &[("CB_FORCESOFTWARE", Both(48577, 48718)), ("BTN_EAX", Both(48578, 48719))],
    checks: &[("CB_FORCESOFTWARE", |settings| &mut settings.sound.force_software)],
    choices: &[Choice {
        tags: ["BTN_EAXLEFT", "BTN_EAX", "BTN_EAXRIGHT"],
        values: &[(0, Both(48573, 48746)), (1, Both(48574, 48747)), (2, Both(48575, 48748)), (3, Both(48576, 48749))],
        setting: |settings| &mut settings.sound.environment,
    }],
    reset: |settings, _| {
        let first = Settings::default().sound;
        (settings.sound.environment, settings.sound.force_software) = (first.environment, first.force_software);
    },
    is_draft: true,
    ..NOTHING
};

/// K1 0x006e2600, K2 0x007dc410.
static MOUSE: Page = Page {
    look: Look { layout: "optmouse", first: "SLI_MOUSESEN", ..NOTHING.look },
    help: &[("SLI_MOUSESEN", Both(48013, 48721)), ("CB_REVBUTTONS", Both(48450, 48722))],
    checks: &[("CB_REVBUTTONS", |settings| &mut settings.mouse.reverse_buttons)],
    sliders: &[("SLI_MOUSESEN", |settings| &mut settings.mouse.sensitivity)],
    reset: |settings, _| settings.mouse = MouseSettings { sensitivity: 44, reverse_buttons: false },
    ..NOTHING
};
