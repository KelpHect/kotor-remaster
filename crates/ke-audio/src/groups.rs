use ke_formats::{Game, TwoDa};
use ke_frame::{Reach, SoundGroup, SoundMode, SoundSettings};

/// How the sounds of a kind behave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Group {
    /// The smaller, the more important.
    pub priority: u8,
    /// The full level of its sounds, from 0 to 127.
    pub volume: u8,
    /// How many of them play at once.
    pub most: u8,
    /// Whether one of them makes room for another when there are too many. Otherwise the new one has to do without.
    pub gives_way: bool,
    pub reach: Reach,
    /// By how much of its pitch each playing may differ.
    pub variance: f32,
}

/// The rows of `prioritygroups.2da`, one for each [`SoundGroup`].
#[derive(Clone, Debug)]
pub(crate) struct Groups([Group; Groups::COUNT]);

impl Groups {
    const COUNT: usize = SoundGroup::Bark as usize + 1;

    /// Reads the table. An empty cell means the value that the original starts with (K1 0x005d7bd0, K2 0x00709140).
    pub fn read(table: &TwoDa, game: Game) -> Self {
        // K2 has other values for the Xbox.
        let column = |name: &str| match game {
            Game::K1 => table.column(name),
            Game::K2 => table.column(&format!("{name}_pc")),
        };
        let (volume, near, far) = (column("volume"), column("maxvolumedist"), column("minvolumedist"));
        let [priority, most, interrupt] = ["priority", "maxplaying", "interrupt"].map(|name| table.column(name));
        let variance = table.column("playbackvariance");
        Self(std::array::from_fn(|row| Group {
            priority: table.int(row, priority).unwrap_or(0) as u8,
            volume: table.int(row, volume).unwrap_or(127) as u8,
            most: table.int(row, most).unwrap_or(255) as u8,
            gives_way: table.int(row, interrupt).unwrap_or(1) != 0,
            // One distance alone doesn't count.
            reach: match (table.float(row, near), table.float(row, far)) {
                (Some(near), Some(far)) => Reach { near, far },
                _ => Reach { near: 10.0, far: 20.0 },
            },
            variance: table.float(row, variance).unwrap_or(0.0),
        }))
    }

    pub fn get(&self, group: SoundGroup) -> &Group {
        &self.0[group as usize]
    }

    /// Changes the full level of the sounds of a group that start from now on.
    pub fn set_volume(&mut self, group: SoundGroup, volume: u8) {
        self.0[group as usize].volume = volume;
    }
}

/// How loud the player wants to hear each kind of sound, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Volumes {
    pub music: f32,
    pub voice: f32,
    pub effects: f32,
    pub movie: f32,
}

impl From<&SoundSettings> for Volumes {
    fn from(settings: &SoundSettings) -> Self {
        let [music, voice, effects, movie] = [settings.music, settings.voices, settings.effects, settings.movies]
            .map(|percent| f32::from(percent) / 100.0);
        Self { music, voice, effects, movie }
    }
}

impl Volumes {
    /// The setting that a group follows (K1 0x005d6a90).
    pub fn of(&self, group: SoundGroup) -> f32 {
        match group {
            SoundGroup::Stinger | SoundGroup::Music => self.music,
            SoundGroup::PlayerVoice
            | SoundGroup::Speech
            | SoundGroup::LargeVoice
            | SoundGroup::CreatureVoice
            | SoundGroup::Bark => self.voice,
            _ => self.effects,
        }
    }
}

/// Whether sounds of this group stand still in a mode (K1 0x005d82c0, K2 0x0070a620).
pub(crate) fn is_held(mode: SoundMode, group: SoundGroup) -> bool {
    let is_music = matches!(group, SoundGroup::Stinger | SoundGroup::Music | SoundGroup::Interface);
    match mode {
        SoundMode::Playing | SoundMode::Muted => false,
        SoundMode::Paused => !is_music && group != SoundGroup::AreaLoop,
        SoundMode::Screen => !is_music,
        SoundMode::Movie | SoundMode::Away => true,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A table in which every group has the priority of its number, unless `rows` says something else about it: priority,
    /// volume, most, whether it gives way, near and far.
    pub fn groups(rows: &[(SoundGroup, [u32; 6])]) -> Groups {
        let mut text =
            "2DA V2.0\n\nlabel priority volume maxplaying interrupt maxvolumedist minvolumedist\n".to_owned();
        for row in 0..Groups::COUNT {
            let changed = rows.iter().find(|(group, _)| *group as usize == row).map(|(_, values)| *values);
            let values = changed.unwrap_or([row as u32, 127, 100, 0, 10, 20]).map(|value| value.to_string());
            text += &format!("{row} group {}\n", values.join(" "));
        }
        Groups::read(&TwoDa::read(text.as_bytes()).expect("a table"), Game::K1)
    }

    #[test]
    fn empty_cells_have_the_values_of_the_original() {
        let table = "2DA V2.0\n\nlabel priority volume_pc maxplaying interrupt maxvolumedist_pc minvolumedist_pc volume\n\
                     0 a 7 90 3 0 2.5 40 1\n1 b **** **** **** **** **** **** 1\n2 c **** **** **** **** 5 **** 1\n";
        let groups = Groups::read(&TwoDa::read(table.as_bytes()).expect("a table"), Game::K2);
        let reach = Reach { near: 2.5, far: 40.0 };
        let first = Group { priority: 7, volume: 90, most: 3, gives_way: false, reach, variance: 0.0 };
        assert_eq!(*groups.get(SoundGroup::Unmaskable), first);
        let reach = Reach { near: 10.0, far: 20.0 };
        let empty = Group { priority: 0, volume: 127, most: 255, gives_way: true, reach, variance: 0.0 };
        assert_eq!(*groups.get(SoundGroup::Stinger), empty);
        assert_eq!(*groups.get(SoundGroup::Music), empty, "one distance alone");
        assert_eq!(*groups.get(SoundGroup::Bark), empty, "a table that is too short");
    }

    #[test]
    fn menus_hold_the_world_but_not_the_music() {
        let held = |mode| {
            let groups = [SoundGroup::Music, SoundGroup::Interface, SoundGroup::AreaLoop, SoundGroup::Combat];
            groups.map(|group| is_held(mode, group))
        };
        assert_eq!(held(SoundMode::Playing), [false; 4]);
        assert_eq!(held(SoundMode::Paused), [false, false, false, true]);
        assert_eq!(held(SoundMode::Screen), [false, false, true, true]);
        assert_eq!(held(SoundMode::Movie), [true; 4]);
    }
}
