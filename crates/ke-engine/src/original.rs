//! The options that the player has set in the original game. They are read once, when the program meets a game for the first
//! time, and the original's file is never written.

use std::fs;
use std::path::Path;

use ke_formats::{Game, TwoDa};
use ke_frame::{KeySetting, Settings};

/// The name of the original's file in its folder.
fn file_name(game: Game) -> &'static str {
    match game {
        Game::K1 => "swkotor.ini",
        Game::K2 => "swkotor2.ini",
    }
}

/// Changes settings to what the original has. `keymap` is `keymap.2da`, without which the keys stay as they are.
pub fn take_over(settings: &mut Settings, root: &Path, game: Game, keymap: Option<&TwoDa>) {
    let path = root.join(file_name(game));
    match fs::read(&path) {
        Ok(bytes) => {
            read(&File(&String::from_utf8_lossy(&bytes)), settings, game, keymap);
            ke_log::info!("the options of {} are taken over", path.display());
        }
        Err(error) => ke_log::info!("no options are taken over: {}: {error}", path.display()),
    }
}

/// The text of a file with sections and lines such as `Shadows=1`.
struct File<'a>(&'a str);

impl File<'_> {
    /// A value. Of several sections with the same name only the first one counts, as for Windows.
    fn text(&self, section: &str, key: &str) -> Option<&str> {
        let lines = self.0.lines().map(str::trim);
        let is_start = |line: &&str| {
            let name = line.strip_prefix('[').and_then(|line| line.split(']').next());
            name.is_some_and(|name| name.trim().eq_ignore_ascii_case(section))
        };
        let inside = lines.skip_while(|line| !is_start(line)).skip(1).take_while(|line| !line.starts_with('['));
        let mut values = inside.filter_map(|line| line.split_once('='));
        values.find(|(name, _)| name.trim().eq_ignore_ascii_case(key)).map(|(_, value)| value.trim())
    }

    fn number(&self, section: &str, key: &str) -> Option<i32> {
        self.text(section, key)?.parse::<f32>().ok().map(|number| number as i32)
    }
}

/// The names are those that the original reads (K1 0x0061dbe0, K2 0x007b88b0).
fn read(file: &File, settings: &mut Settings, game: Game, keymap: Option<&TwoDa>) {
    let Settings { gameplay, feedback, auto_pause, graphics, sound, mouse, keys } = settings;
    let switches = [
        ("Game Options", "Auto Level Up NPCs", &mut gameplay.auto_level_up),
        ("Game Options", "Mouse Look", &mut gameplay.mouse_look),
        ("Game Options", "AutoSave", &mut gameplay.auto_save),
        ("Game Options", "Reverse Minigame YAxis", &mut gameplay.reverse_minigames),
        ("Game Options", "Reverse Ingame YAxis", &mut gameplay.reverse_view),
        ("Game Options", "Combat Movement", &mut gameplay.movement_in_combat),
        ("Game Options", "Hide Unequippable", &mut feedback.hide_unequippable),
        ("Game Options", "Tutorial Popups", &mut feedback.tutorials),
        ("Game Options", "Subtitles", &mut feedback.subtitles),
        ("Game Options", "Mini Map", &mut feedback.mini_map),
        ("Game Options", "Floating Numbers", &mut feedback.floating_numbers),
        ("Game Options", "Status Summary", &mut feedback.status_summary),
        ("Game Options", "Hide InGame GUI", &mut feedback.hide_quick_menu),
        ("Game Options", "Use Small Fonts", &mut feedback.small_font),
        ("Game Options", "Enable Tooltips", &mut feedback.tooltips),
        ("Game Options", "Reverse Mouse Buttons", &mut mouse.reverse_buttons),
        ("Autopause Options", "End Of Combat Round", &mut auto_pause.end_of_round),
        ("Autopause Options", "Enemy Sighted", &mut auto_pause.enemy_sighted),
        ("Autopause Options", "Mine Sighted", &mut auto_pause.mine_sighted),
        ("Autopause Options", "Party Killed", &mut auto_pause.party_killed),
        ("Autopause Options", "Action Menu", &mut auto_pause.action_menu),
        ("Autopause Options", "New Target Selected", &mut auto_pause.new_target),
        ("Graphics Options", "Shadows", &mut graphics.shadows),
        ("Graphics Options", "Soft Shadows", &mut graphics.soft_shadows),
        ("Graphics Options", "Grass", &mut graphics.grass),
        ("Graphics Options", "Frame Buffer", &mut graphics.frame_buffer_effects),
        ("Graphics Options", "ForceSpeed", &mut graphics.force_speed_blur),
        ("Graphics Options", "FullScreen", &mut graphics.full_screen),
        ("Sound Options", "Force Software", &mut sound.force_software),
    ];
    for (section, key, setting) in switches {
        *setting = file.number(section, key).map_or(*setting, |value| value != 0);
    }
    let numbers = [
        ("Game Options", "Difficulty Level", 2, &mut gameplay.difficulty),
        ("Game Options", "Mouse Sensitivity", 100, &mut mouse.sensitivity),
        ("Graphics Options", "Brightness", 100, &mut graphics.gamma),
        ("Graphics Options", "Texture Quality", 2, &mut graphics.texture_quality),
        ("Graphics Options", "Anti Aliasing", 8, &mut graphics.antialiasing),
        ("Graphics Options", "Anisotropy", 16, &mut graphics.anisotropy),
        ("Sound Options", "Music Volume", 100, &mut sound.music),
        ("Sound Options", "Voiceover Volume", 100, &mut sound.voices),
        ("Sound Options", "Sound Effects Volume", 100, &mut sound.effects),
        ("Sound Options", "Movie Volume", 100, &mut sound.movies),
        ("Sound Options", "EAX", 3, &mut sound.environment),
    ];
    for (section, key, most, setting) in numbers {
        *setting = file.number(section, key).map_or(*setting, |value| value.clamp(0, most) as u8);
    }
    // Direct3D has 1, 2, 4 and 8 samples, and powers of two for the other.
    let power = |value: u8| 1 << value.max(1).ilog2();
    graphics.antialiasing = if graphics.antialiasing < 2 { 0 } else { power(graphics.antialiasing) };
    graphics.anisotropy = power(graphics.anisotropy);
    let side = |key| file.number("Graphics Options", key).and_then(|side| u32::try_from(side).ok());
    if let (false, Some(width @ 640..), Some(height @ 480..)) = (graphics.full_screen, side("Width"), side("Height")) {
        graphics.window = [width, height];
    }
    if let Some(table) = keymap {
        *keys = changed_keys(file, table);
    }
    if game == Game::K2 {
        // Its options don't have them.
        (feedback.small_font, sound.environment) = (false, 0);
    }
}

/// The keys that the player has changed: every action has a line with its label in the table (K1 0x006ece60).
fn changed_keys(file: &File, table: &TwoDa) -> Vec<KeySetting> {
    let (usual, fixed) = (table.column("language0"), table.column("forcedisplay"));
    let change = |row: usize| {
        let number = file.number("Keymapping", table.label(row)?)?;
        let is_changed = Some(number) != table.int(row, usual) && table.int(row, fixed) != Some(1);
        is_changed.then(|| KeySetting { action: row as u32, key: ke_ui::key_of_keymap(number) })
    };
    (0..table.rows()).filter_map(change).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &[u8] = b"2DA V2.0\n\nname language0 forcedisplay\naction204 Before 67 0\naction224 Pause 90 1\n\
                           action280a Up 73 0\n";

    fn read_text(text: &str, game: Game) -> Settings {
        let mut settings = Settings::default();
        read(&File(text), &mut settings, game, Some(&TwoDa::read(TABLE).expect("a table")));
        settings
    }

    #[test]
    fn the_original_says_what_the_player_wants() {
        let text = "[Sound Options]\r\nMusic Volume=20\r\nEAX=0\r\n\r\n[Game Options]\r\nSubtitles=0\r\nMouse Look=1\r\n\
                    Difficulty Level=9\r\n[Graphics Options]\r\nFullScreen=0\r\nWidth=1280\r\nHeight=960\r\n\
                    Anti Aliasing=6\r\nAnisotropy=8\r\nV-Sync=0\r\n[Autopause Options]\r\nEnd Of Combat Round=1\r\n\
                    [Keymapping]\r\nAction204=60\r\nAction224=60\r\nAction280A=73\r\n";
        let settings = read_text(text, Game::K1);
        assert_eq!((settings.sound.music, settings.sound.voices, settings.sound.environment), (20, 85, 0));
        assert!(!settings.feedback.subtitles && settings.gameplay.mouse_look && settings.auto_pause.end_of_round);
        assert_eq!(settings.gameplay.difficulty, 2, "there is nothing harder");
        let graphics = &settings.graphics;
        assert_eq!((graphics.full_screen, graphics.window), (false, [1280, 960]));
        assert_eq!((graphics.antialiasing, graphics.anisotropy), (4, 8));
        assert!(graphics.vertical_sync, "the original turns it off for everybody, which nobody has asked for");
        // 60 is J, and the key for the pause can't be changed.
        assert_eq!(settings.keys, [KeySetting { action: 0, key: Some(0x24) }]);
    }

    #[test]
    fn only_the_first_section_of_a_name_counts() {
        let text = "[Game Options]\nSubtitles =0\n[Game Options]\nSubtitles=1\nDifficulty Level=2\n";
        let settings = read_text(text, Game::K2);
        assert_eq!((settings.feedback.subtitles, settings.gameplay.difficulty), (false, 1));
        let nonsense =
            "Subtitles=0\n[Game Options\n]=\n[Sound Options]\nMusic Volume=loud\nVoiceover Volume=-5\n\u{fffd}";
        let settings = read_text(nonsense, Game::K1);
        assert_eq!((settings.feedback.subtitles, settings.sound.music, settings.sound.voices), (true, 85, 0));
    }

    #[test]
    fn without_a_file_nothing_changes() {
        let mut settings = Settings::default();
        take_over(&mut settings, Path::new("nowhere"), Game::K1, None);
        assert_eq!(settings, Settings::default());
    }
}
