use ke_formats::gff::Gender;
use ke_formats::{
    Column, FormatError, Game, ReadError, ResId, ResRef, ResType, Resources, Ssf, Stream, TalkTable, TwoDa,
};

use crate::groups::Groups;
use crate::library::SoundFile;

/// A row of `ambientmusic.2da`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Track {
    pub file: Option<ResRef>,
    /// One of these ends a fight.
    pub stingers: Vec<ResRef>,
}

/// A row of `footstepsounds.2da`: how one kind of feet sounds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Feet {
    /// The change of pitch, if the table says something about it.
    pub variance: Option<f32>,
    /// Wheels and the like have a sound of their own instead of steps.
    pub rolls: bool,
    /// Three steps for every row of `surfacemat.2da`.
    pub steps: Vec<[Option<ResRef>; 3]>,
}

/// What the tables of a game say about its sounds.
#[derive(Clone, Debug)]
pub struct Tables {
    pub(crate) game: Game,
    pub(crate) groups: Groups,
    pub(crate) music: Vec<Track>,
    /// The rows of `ambientsound.2da`.
    pub(crate) backgrounds: Vec<Option<ResRef>>,
    /// The rows of `guisounds.2da`.
    pub(crate) interface: Vec<Option<ResRef>>,
    pub(crate) feet: Vec<Feet>,
    /// The sound sets: the rows of `soundset.2da`, and the recordings of each.
    pub(crate) calls: Vec<Vec<Option<ResRef>>>,
}

impl Tables {
    /// Reads the tables, and the sound sets of all creatures.
    ///
    /// # Errors
    ///
    /// Fails when one of the tables is missing or damaged. A sound set that is damaged is only reported to the log.
    pub fn read(resources: &Resources, game: Game, texts: &TalkTable) -> Result<Self, ReadError> {
        let table = |name: &str| -> Result<TwoDa, ReadError> {
            let name = ResRef::new(name).unwrap_or_default();
            let id = ResId::new(name, ResType::TWO_DA);
            let bytes = resources.read(id)?;
            TwoDa::read(&bytes).map_err(|cause| ReadError::Format { path: id.to_string().into(), cause })
        };
        let sets = table("soundset")?;
        let names = files(&sets, "resref");
        let calls = names.into_iter().map(|name| name.map(|name| calls(resources, name, texts)).unwrap_or_default());
        Ok(Self {
            game,
            groups: Groups::read(&table("prioritygroups")?, game),
            music: tracks(&table("ambientmusic")?),
            backgrounds: files(&table("ambientsound")?, "resource"),
            interface: files(&table("guisounds")?, "soundresref"),
            feet: feet(&table("footstepsounds")?, &table("surfacemat")?),
            calls: calls.collect(),
        })
    }

    /// Every file that the tables name.
    pub fn files(&self) -> Vec<SoundFile> {
        let music = self.music.iter().filter_map(|track| track.file).chain(self.backgrounds.iter().copied().flatten());
        let steps = self.feet.iter().flat_map(|feet| feet.steps.iter().flatten()).copied().flatten();
        let stingers = self.music.iter().flat_map(|track| track.stingers.iter().copied());
        let file = |stream| move |name| SoundFile { name, stream };
        let streams = music.map(file(Some(Stream::Music)));
        let effects = stingers.chain(self.calls.iter().flatten().copied().flatten()).map(file(Some(Stream::Effect)));
        let resources = steps.chain(self.interface.iter().copied().flatten()).map(file(None));
        streams.chain(effects).chain(resources).collect()
    }
}

fn cell(table: &TwoDa, row: usize, column: Column) -> Option<ResRef> {
    ResRef::new(table.text(row, column)?).filter(|name| !name.is_empty())
}

fn files(table: &TwoDa, column: &str) -> Vec<Option<ResRef>> {
    let column = table.column(column);
    (0..table.rows()).map(|row| cell(table, row, column)).collect()
}

fn tracks(table: &TwoDa) -> Vec<Track> {
    let file = table.column("resource");
    let stingers = ["stinger1", "stinger2", "stinger3"].map(|name| table.column(name));
    let track = |row| Track {
        file: cell(table, row, file),
        // The original counts them up to the first empty one (K1 0x0068db30).
        stingers: stingers.iter().map_while(|column| cell(table, row, *column)).collect(),
    };
    (0..table.rows()).map(track).collect()
}

fn feet(table: &TwoDa, surfaces: &TwoDa) -> Vec<Feet> {
    let names = surfaces.column("name");
    let steps: Vec<[Column; 3]> = (0..surfaces.rows())
        .map(|row| {
            let name = surfaces.text(row, names).unwrap_or_default().to_lowercase();
            // A surface without a name has no column, and so no sound.
            [0, 1, 2].map(|step| table.column(&format!("{name}{step}")))
        })
        .collect();
    let (rolling, offset) = (table.column("rolling"), table.column("pitchoffset"));
    let feet = |row| Feet {
        // The table also has a negative one, which the original makes 0 (K1 0x005dba40).
        variance: table.float(row, offset).filter(|offset| *offset != 0.0).map(|offset| offset.clamp(0.0, 1.0)),
        rolls: cell(table, row, rolling).is_some(),
        steps: steps.iter().map(|columns| columns.map(|column| cell(table, row, column))).collect(),
    };
    (0..table.rows()).map(feet).collect()
}

fn calls(resources: &Resources, name: ResRef, texts: &TalkTable) -> Vec<Option<ResRef>> {
    let id = ResId::new(name, ResType::SSF);
    let read = || -> Result<Ssf, String> {
        let bytes = resources.read(id).map_err(|error| error.to_string())?;
        Ssf::read(&bytes).map_err(|error: FormatError| format!("{id}: {error}"))
    };
    match read() {
        Ok(set) => (0..28).map(|line| texts.line(set.line(line)?, Gender::Male)?.sound).collect(),
        Err(error) => {
            ke_log::warn!("{error}");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> TwoDa {
        TwoDa::read(format!("2DA V2.0\n\n{text}").as_bytes()).expect("a table")
    }

    fn name(text: &str) -> Option<ResRef> {
        Some(ResRef::new(text).expect("a name"))
    }

    #[test]
    fn a_fight_can_end_with_as_many_stingers_as_come_first() {
        let tracks = tracks(&table("resource stinger1 stinger2 stinger3\n0 a b **** c\n1 **** **** x ****\n"));
        assert_eq!(tracks[0], Track { file: name("a"), stingers: vec![ResRef::new("b").expect("a name")] });
        assert_eq!(tracks[1], Track::default());
    }

    #[test]
    fn steps_are_found_by_the_name_of_the_surface() {
        let surfaces = table("name\n0 Dirt\n1 ****\n2 Metal\n");
        let steps = table(
            "pitchoffset rolling dirt0 dirt1 dirt2 metal0 metal1 metal2\n0 **** **** a b c d e f\n1 0.3 wheel **** **** \
             **** **** **** ****\n2 -0.3 **** a a a **** **** ****\n",
        );
        let feet = feet(&steps, &surfaces);
        assert_eq!(feet[0].steps, [[name("a"), name("b"), name("c")], [None; 3], [name("d"), name("e"), name("f")]]);
        assert_eq!((feet[0].variance, feet[0].rolls), (None, false));
        assert_eq!((feet[1].variance, feet[1].rolls), (Some(0.3), true));
        assert_eq!(feet[2].variance, Some(0.0));
    }
}
