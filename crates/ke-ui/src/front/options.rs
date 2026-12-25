use ke_frame::{MouseSettings, ProgramCommand, Settings};

use crate::front::{KeyMapping, Resolution};
use crate::{Adjust, Look, Placement, Row, RowLook, Screen, Ui};

/// A page of the options. All of them work the same way and differ only in which control shows which setting.
#[derive(Debug)]
pub struct Options {
    page: &'static Page,
    /// The explanation on show. It stays until a control with another one is lit.
    help: u32,
    /// The settings while the page can still be left without a change.
    draft: Option<Settings>,
}

/// Finds a setting.
type Setting<T> = fn(&mut Settings) -> &mut T;

/// Something for each of some controls, which are named by their tags.
type Tagged<T> = &'static [(&'static str, T)];

/// What a page of the options consists of: which control shows which setting.
#[derive(Debug)]
struct Page {
    look: Look,
    /// The list for the explanations.
    help_list: &'static str,
    /// What a control explains when it is lit, by its place in the table of all texts.
    help: Tagged<u32>,
    checks: Tagged<Setting<bool>>,
    sliders: Tagged<Setting<u8>>,
    choices: &'static [Choice],
    /// Checks in a list.
    rows: &'static [CheckRow],
    pages: Tagged<fn(&mut Ui)>,
    /// Gives the settings of the page the values that the original's button goes to (K1 0x0061d4e0 to 0x0061d9d0).
    reset: fn(&mut Settings),
    /// Whether changes count only when the page is left with its first button, and are dropped by the other.
    is_draft: bool,
}

/// A setting with a few values that have names.
#[derive(Debug)]
struct Choice {
    /// The buttons to the value before, for the value itself, and to the next.
    tags: [&'static str; 3],
    values: &'static [(u8, u32)],
    setting: Setting<u8>,
}

/// A check in the list of a page.
#[derive(Debug)]
struct CheckRow {
    name: u32,
    help: u32,
    setting: Setting<bool>,
}

const LIST: &str = "LB_OPTIONS";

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
        Self { page, help: 0, draft: None }
    }
}

impl Screen for Options {
    fn look(&self) -> Look {
        self.page.look
    }

    fn adjust(&self, layout: &mut Adjust) {
        // K1 0x006e3e80 moves the buttons of the main page after loading them, and lets their frames pulse.
        if self.page.look.layout == MAIN.look.layout {
            for (button, _) in MAIN.pages {
                layout.move_by(button, [0, 20]);
                layout.pulse_frame(button);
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
        for (tag, setting) in page.checks {
            let setting = setting(&mut new);
            *setting = ui.check(tag, *setting).unwrap_or(*setting);
        }
        for (tag, setting) in page.sliders {
            let setting = setting(&mut new);
            *setting = ui.slider(tag, i32::from(*setting)).map_or(*setting, |value| value as u8);
        }
        for Choice { tags, values, setting } in page.choices {
            let setting = setting(&mut new);
            let value = values.iter().position(|(value, _)| value == setting).unwrap_or(0);
            let names: Vec<u32> = values.iter().map(|(_, name)| *name).collect();
            if let Some(value) = ui.choice(*tags, &names, value) {
                *setting = values[value].0;
            }
        }
        if !page.rows.is_empty() {
            let row = |row: &CheckRow| {
                let row_text = Row::new(&*ui.string(row.name)).looking(RowLook::Check);
                Row { on: *(row.setting)(&mut new), ..row_text }
            };
            let rows: Vec<Row> = page.rows.iter().map(row).collect();
            if let Some(row) = ui.list(LIST, &rows) {
                let setting = (page.rows[row].setting)(&mut new);
                *setting = !*setting;
            }
            if let Some(row) = ui.chosen(LIST) {
                self.help = page.rows[row].help;
            }
        }
        let help = ui.string(self.help);
        ui.description(page.help_list, &*help);
        for (button, open) in page.pages {
            if ui.pressed(button) {
                open(ui);
            }
        }

        if page.look.layout != MAIN.look.layout && ui.pressed("BTN_DEFAULT") {
            (page.reset)(&mut new);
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
        backdrop: Some("back"),
        placement: Placement::Middle,
        parts: &[],
        is_passive: false,
        is_beside: false,
        takes_keys: false,
        takes_tab: false,
        stops_game: false,
    },
    help_list: "LB_DESC",
    help: &[],
    checks: &[],
    sliders: &[],
    choices: &[],
    rows: &[],
    pages: &[],
    reset: |_| {},
    is_draft: false,
};

/// K1 0x006e3e80.
static MAIN: Page = Page {
    look: Look { layout: "optionsmain", first: "BTN_GAMEPLAY", fleeting: &["BTN_BACK"], ..NOTHING.look },
    help: &[
        ("BTN_GAMEPLAY", 48006),
        ("BTN_FEEDBACK", 48537),
        ("BTN_AUTOPAUSE", 48572),
        ("BTN_GRAPHICS", 48010),
        ("BTN_SOUND", 48012),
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

/// K1 0x006e69a0.
static GAMEPLAY: Page = Page {
    look: Look {
        layout: "optgameplay",
        first: "BTN_DIFFICULTY",
        fleeting: &["BTN_DIFFLEFT", "BTN_DIFFRIGHT", "BTN_KEYMAP", "BTN_MOUSE", "BTN_BACK", "BTN_DEFAULT"],
        ..NOTHING.look
    },
    help: &[
        ("BTN_DIFFICULTY", 42265),
        ("CB_LEVELUP", 42266),
        ("CB_INVERTCAM", 48014),
        ("CB_AUTOSAVE", 38038),
        ("CB_REVERSE", 48213),
        ("CB_DISABLEMOVE", 42484),
    ],
    checks: &[
        ("CB_LEVELUP", |settings| &mut settings.gameplay.auto_level_up),
        ("CB_INVERTCAM", |settings| &mut settings.gameplay.mouse_look),
        ("CB_AUTOSAVE", |settings| &mut settings.gameplay.auto_save),
        ("CB_REVERSE", |settings| &mut settings.gameplay.reverse_minigames),
        ("CB_DISABLEMOVE", |settings| &mut settings.gameplay.movement_in_combat),
    ],
    choices: &[Choice {
        tags: ["BTN_DIFFLEFT", "BTN_DIFFICULTY", "BTN_DIFFRIGHT"],
        // The names in difficultyopt.2da.
        values: &[(0, 42335), (1, 42336), (2, 42337)],
        setting: |settings| &mut settings.gameplay.difficulty,
    }],
    pages: &[("BTN_KEYMAP", |ui| ui.open(KeyMapping::default())), ("BTN_MOUSE", |ui| ui.open(Options::page(&MOUSE)))],
    reset: |settings| settings.gameplay = Default::default(),
    ..NOTHING
};

/// K1 0x006e2a70, 0x006e1300.
static FEEDBACK: Page = Page {
    look: Look { layout: "optfeedback", first: LIST, ..NOTHING.look },
    rows: &[
        CheckRow { name: 42279, help: 42286, setting: |settings| &mut settings.feedback.hide_unequippable },
        CheckRow { name: 42280, help: 42287, setting: |settings| &mut settings.feedback.tutorials },
        CheckRow { name: 42281, help: 42288, setting: |settings| &mut settings.feedback.subtitles },
        CheckRow { name: 42283, help: 42289, setting: |settings| &mut settings.feedback.mini_map },
        CheckRow { name: 42285, help: 42291, setting: |settings| &mut settings.feedback.floating_numbers },
        CheckRow { name: 42450, help: 42451, setting: |settings| &mut settings.feedback.status_summary },
        CheckRow { name: 49061, help: 49065, setting: |settings| &mut settings.feedback.hide_quick_menu },
        CheckRow { name: 49062, help: 49066, setting: |settings| &mut settings.feedback.small_font },
        CheckRow { name: 49115, help: 49114, setting: |settings| &mut settings.feedback.tooltips },
    ],
    reset: |settings| settings.feedback = Default::default(),
    ..NOTHING
};

/// K1 0x006e76a0.
static AUTO_PAUSE: Page = Page {
    look: Look { layout: "optautopause", first: "CB_ENDROUND", ..NOTHING.look },
    help_list: "LB_DETAILS",
    help: &[
        ("CB_ENDROUND", 42445),
        ("CB_ENEMYSIGHTED", 42446),
        ("CB_MINESIGHTED", 49117),
        ("CB_PARTYKILLED", 42447),
        ("CB_ACTIONMENU", 48416),
        ("CB_TRIGGERS", 48214),
    ],
    checks: &[
        ("CB_ENDROUND", |settings| &mut settings.auto_pause.end_of_round),
        ("CB_ENEMYSIGHTED", |settings| &mut settings.auto_pause.enemy_sighted),
        ("CB_MINESIGHTED", |settings| &mut settings.auto_pause.mine_sighted),
        ("CB_PARTYKILLED", |settings| &mut settings.auto_pause.party_killed),
        ("CB_ACTIONMENU", |settings| &mut settings.auto_pause.action_menu),
        ("CB_TRIGGERS", |settings| &mut settings.auto_pause.new_target),
    ],
    reset: |settings| settings.auto_pause = Default::default(),
    ..NOTHING
};

/// K1 0x006e2e70.
static GRAPHICS: Page = Page {
    look: Look {
        layout: "optgraphics",
        first: "SLI_GAMMA",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_ADVANCED"],
        ..NOTHING.look
    },
    help: &[("SLI_GAMMA", 42310), ("BTN_RESOLUTION", 47967), ("CB_SHADOWS", 47951), ("CB_GRASS", 47955)],
    checks: &[
        ("CB_SHADOWS", |settings| &mut settings.graphics.shadows),
        ("CB_GRASS", |settings| &mut settings.graphics.grass),
    ],
    sliders: &[("SLI_GAMMA", |settings| &mut settings.graphics.gamma)],
    pages: &[
        ("BTN_RESOLUTION", |ui| ui.open(Resolution)),
        ("BTN_ADVANCED", |ui| ui.open(Options::page(&GRAPHICS_ADVANCED))),
    ],
    reset: |settings| {
        let first = Settings::default().graphics;
        let graphics = &mut settings.graphics;
        (graphics.gamma, graphics.shadows, graphics.grass) = (first.gamma, first.shadows, first.grass);
    },
    ..NOTHING
};

/// K1 0x006e16e0.
static GRAPHICS_ADVANCED: Page = Page {
    look: Look {
        layout: "optgraphicsadv",
        first: "BTN_ANTIALIAS",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"],
        ..NOTHING.look
    },
    help: &[
        ("BTN_ANTIALIAS", 47971),
        ("BTN_ANTIALIASLEFT", 47971),
        ("BTN_ANTIALIASRIGHT", 47971),
        ("BTN_TEXQUAL", 47965),
        ("BTN_TEXQUALLEFT", 47965),
        ("BTN_TEXQUALRIGHT", 47965),
        ("CB_FRAMEBUFF", 47957),
        ("BTN_ANISOTROPY", 47961),
        ("BTN_ANISOTROPYLEFT", 47961),
        ("BTN_ANISOTROPYRIGHT", 47961),
        ("CB_SOFTSHADOWS", 47953),
        ("CB_VSYNC", 47969),
    ],
    checks: &[
        ("CB_FRAMEBUFF", |settings| &mut settings.graphics.frame_buffer_effects),
        ("CB_SOFTSHADOWS", |settings| &mut settings.graphics.soft_shadows),
        ("CB_VSYNC", |settings| &mut settings.graphics.vertical_sync),
    ],
    choices: &[
        Choice {
            tags: ["BTN_ANTIALIASLEFT", "BTN_ANTIALIAS", "BTN_ANTIALIASRIGHT"],
            values: &[(0, 47996), (2, 47997), (4, 47999), (6, 49124), (8, 49125)],
            setting: |settings| &mut settings.graphics.antialiasing,
        },
        Choice {
            tags: ["BTN_TEXQUALLEFT", "BTN_TEXQUAL", "BTN_TEXQUALRIGHT"],
            // The names in texpacks.2da.
            values: &[(0, 48003), (1, 48004), (2, 48005)],
            setting: |settings| &mut settings.graphics.texture_quality,
        },
        Choice {
            tags: ["BTN_ANISOTROPYLEFT", "BTN_ANISOTROPY", "BTN_ANISOTROPYRIGHT"],
            values: &[(1, 49079), (2, 49080), (4, 49081), (8, 49082), (16, 49083)],
            setting: |settings| &mut settings.graphics.anisotropy,
        },
    ],
    reset: |settings| {
        let first = Settings::default().graphics;
        let graphics = &mut settings.graphics;
        graphics.frame_buffer_effects = first.frame_buffer_effects;
        graphics.soft_shadows = true;
        graphics.vertical_sync = first.vertical_sync;
        graphics.antialiasing = first.antialiasing;
        graphics.anisotropy = first.anisotropy;
        graphics.texture_quality = 0;
    },
    is_draft: true,
    ..NOTHING
};

/// K1 0x006e3550.
static SOUND: Page = Page {
    look: Look { layout: "optsound", first: "SLI_MUSIC", ..NOTHING.look },
    help: &[("SLI_MUSIC", 42311), ("SLI_VO", 42312), ("SLI_FX", 42313), ("SLI_MOVIE", 47921)],
    sliders: &[
        ("SLI_MUSIC", |settings| &mut settings.sound.music),
        ("SLI_VO", |settings| &mut settings.sound.voices),
        ("SLI_FX", |settings| &mut settings.sound.effects),
        ("SLI_MOVIE", |settings| &mut settings.sound.movies),
    ],
    pages: &[("BTN_ADVANCED", |ui| ui.open(Options::page(&SOUND_ADVANCED)))],
    reset: |settings| {
        let first = Settings::default().sound;
        let sound = &mut settings.sound;
        (sound.music, sound.voices) = (first.music, first.voices);
        (sound.effects, sound.movies) = (first.effects, first.movies);
    },
    ..NOTHING
};

/// K1 0x006e20a0, 0x006ddd70.
static SOUND_ADVANCED: Page = Page {
    look: Look {
        layout: "optsoundadv",
        first: "CB_FORCESOFTWARE",
        fleeting: &["BTN_BACK", "BTN_DEFAULT", "BTN_CANCEL"],
        ..NOTHING.look
    },
    help: &[("CB_FORCESOFTWARE", 48577), ("BTN_EAX", 48578)],
    checks: &[("CB_FORCESOFTWARE", |settings| &mut settings.sound.force_software)],
    choices: &[Choice {
        tags: ["BTN_EAXLEFT", "BTN_EAX", "BTN_EAXRIGHT"],
        values: &[(0, 48573), (1, 48574), (2, 48575), (3, 48576)],
        setting: |settings| &mut settings.sound.environment,
    }],
    reset: |settings| {
        let first = Settings::default().sound;
        (settings.sound.environment, settings.sound.force_software) = (first.environment, first.force_software);
    },
    is_draft: true,
    ..NOTHING
};

/// K1 0x006e2600.
static MOUSE: Page = Page {
    look: Look { layout: "optmouse", first: "SLI_MOUSESEN", ..NOTHING.look },
    help: &[("SLI_MOUSESEN", 48013), ("CB_REVBUTTONS", 48450)],
    checks: &[("CB_REVBUTTONS", |settings| &mut settings.mouse.reverse_buttons)],
    sliders: &[("SLI_MOUSESEN", |settings| &mut settings.mouse.sensitivity)],
    reset: |settings| settings.mouse = MouseSettings { sensitivity: 44, reverse_buttons: false },
    ..NOTHING
};
