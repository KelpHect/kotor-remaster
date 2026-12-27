use ke_reflect::Reflect;

/// Everything the player can set in the options.
///
/// The defaults are what a new installation of K1 has. The buttons for them in the options of the original go to other
/// values in a few places.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Settings {
    /// How the game plays.
    #[reflect(default)]
    pub gameplay: GameplaySettings,
    /// What the interface tells the player.
    #[reflect(default)]
    pub feedback: FeedbackSettings,
    /// When the game pauses by itself.
    #[reflect(default)]
    pub auto_pause: AutoPauseSettings,
    /// The picture.
    #[reflect(default)]
    pub graphics: GraphicsSettings,
    /// The sound.
    #[reflect(default)]
    pub sound: SoundSettings,
    /// The mouse.
    #[reflect(default)]
    pub mouse: MouseSettings,
    /// Keys that the player has given to other actions than usual.
    #[reflect(default)]
    pub keys: Vec<KeySetting>,
}

/// How the game plays.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct GameplaySettings {
    /// How hard fights are: easy, normal, difficult.
    #[reflect(range = 0..=2)]
    pub difficulty: u8,
    /// Companions choose their feats and skills themselves.
    pub auto_level_up: bool,
    /// The mouse always turns the camera, and there is no pointer.
    pub mouse_look: bool,
    /// Save when the party enters another area.
    pub auto_save: bool,
    /// The key for up turns the view down in minigames.
    pub reverse_minigames: bool,
    /// Moving the mouse up tilts the view up instead of down, outside of minigames. Only K2 has this.
    #[reflect(default)]
    pub reverse_view: bool,
    /// The keys move the character in a fight, too.
    pub movement_in_combat: bool,
}

/// What the interface tells the player.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct FeedbackSettings {
    /// Leave out what a character can't wear when something is chosen to wear.
    pub hide_unequippable: bool,
    /// Explain a thing when it comes up for the first time.
    pub tutorials: bool,
    /// Show what is said.
    pub subtitles: bool,
    /// Show the small map.
    pub mini_map: bool,
    /// Show damage as numbers over the heads.
    pub floating_numbers: bool,
    /// Sum up what the party has got.
    pub status_summary: bool,
    /// Leave out the row of buttons at the top while playing.
    pub hide_quick_menu: bool,
    /// Use the small letters.
    pub small_font: bool,
    /// Explain controls under the pointer.
    pub tooltips: bool,
    /// How large everything on the display is. The original has one size only.
    #[reflect(default = 100, unit = "%", range = 75..=150)]
    pub interface_size: u8,
}

/// When the game pauses by itself.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct AutoPauseSettings {
    /// At the end of each round of a fight.
    pub end_of_round: bool,
    /// When an enemy comes into sight.
    pub enemy_sighted: bool,
    /// When a mine comes into sight.
    pub mine_sighted: bool,
    /// When somebody of the party falls.
    pub party_killed: bool,
    /// While an action is chosen from the menu.
    pub action_menu: bool,
    /// When the player takes another target in a fight.
    pub new_target: bool,
}

/// The picture.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct GraphicsSettings {
    /// How bright the middle tones are.
    #[reflect(range = 0..=100)]
    pub gamma: u8,
    /// Draw the games in the look of the Remaster instead of their own.
    #[reflect(default)]
    pub remaster: bool,
    /// How large the Remaster draws the world before it brings it to the size of the display: 0 is as large as the graphics
    /// card manages, 1 as the display, 2 two thirds of its width and height, 3 ten seventeenths and 4 half of them.
    #[reflect(default, range = 0..=4)]
    pub drawing_size: u8,
    /// Creatures cast shadows.
    pub shadows: bool,
    /// Grass grows where an area has it.
    pub grass: bool,
    /// Blur, the look of cameras, and the picture that bends behind somebody who hides. They need the finished picture.
    pub frame_buffer_effects: bool,
    /// Blur the picture as long as Force Speed is at work. Only K2 has this.
    #[reflect(default = true)]
    pub force_speed_blur: bool,
    /// Shadows have soft edges.
    pub soft_shadows: bool,
    /// Show a picture only when the display is ready for it.
    pub vertical_sync: bool,
    /// How many samples smooth an edge: 0, 2, 4 or 8.
    #[reflect(range = 0..=8)]
    pub antialiasing: u8,
    /// How many samples sharpen a texture seen from the side: 1, 2, 4, 8 or 16.
    #[reflect(range = 1..=16)]
    pub anisotropy: u8,
    /// Which of the three texture packs is used, the smallest first.
    #[reflect(range = 0..=2)]
    pub texture_quality: u8,
    /// Cover the whole display instead of a window.
    pub full_screen: bool,
    /// Width and height of the window.
    pub window: [u32; 2],
}

/// The sound.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct SoundSettings {
    /// How loud music is.
    #[reflect(unit = "%", range = 0..=100)]
    pub music: u8,
    /// How loud voices are.
    #[reflect(unit = "%", range = 0..=100)]
    pub voices: u8,
    /// How loud everything else is.
    #[reflect(unit = "%", range = 0..=100)]
    pub effects: u8,
    /// How loud movies are.
    #[reflect(unit = "%", range = 0..=100)]
    pub movies: u8,
    /// How much of the surroundings is heard in a sound: 0 is nothing, 3 is the most.
    #[reflect(range = 0..=3)]
    pub environment: u8,
    /// Mix without the help of the sound card. It has no meaning any more and is kept for the original's screen.
    pub force_software: bool,
    /// Nothing is heard while another window is in front.
    #[reflect(default = true)]
    pub mute_in_background: bool,
}

/// The mouse.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct MouseSettings {
    /// How far the camera turns for a movement.
    #[reflect(range = 0..=100)]
    pub sensitivity: u8,
    /// The left and the right button change places.
    pub reverse_buttons: bool,
}

/// A key that does something else than usual.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct KeySetting {
    /// The action, by its row in `keymap.2da`.
    pub action: u32,
    /// The key, by its DirectInput scan code. None means that no key does it.
    pub key: Option<u8>,
}

impl Default for GameplaySettings {
    fn default() -> Self {
        Self {
            difficulty: 1,
            auto_level_up: false,
            mouse_look: false,
            auto_save: true,
            reverse_minigames: false,
            reverse_view: false,
            movement_in_combat: true,
        }
    }
}

impl Default for FeedbackSettings {
    fn default() -> Self {
        Self {
            hide_unequippable: false,
            tutorials: true,
            subtitles: true,
            mini_map: true,
            floating_numbers: true,
            status_summary: true,
            hide_quick_menu: false,
            small_font: false,
            tooltips: true,
            interface_size: 100,
        }
    }
}

impl Default for AutoPauseSettings {
    fn default() -> Self {
        Self {
            end_of_round: false,
            enemy_sighted: true,
            mine_sighted: true,
            party_killed: true,
            action_menu: false,
            new_target: true,
        }
    }
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            gamma: 57,
            remaster: false,
            drawing_size: 0,
            shadows: true,
            grass: true,
            frame_buffer_effects: true,
            force_speed_blur: true,
            soft_shadows: false,
            // The original's file turns it off, for the slow computers of its time.
            vertical_sync: true,
            antialiasing: 0,
            anisotropy: 1,
            texture_quality: 2,
            full_screen: true,
            window: [1280, 720],
        }
    }
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            music: 85,
            voices: 85,
            effects: 85,
            movies: 100,
            environment: 3,
            force_software: false,
            mute_in_background: true,
        }
    }
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self { sensitivity: 33, reverse_buttons: false }
    }
}
