use ke_math::Vec3;

use crate::{CodePage, FormatError, ResRef, Result, scan};

/// The layout of an area: which models it is made of, and where they stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyt {
    /// The rooms.
    pub rooms: Vec<LytModel>,
    /// The track of a swoop race.
    pub tracks: Vec<LytModel>,
    /// What stands in the way on the track.
    pub obstacles: Vec<LytModel>,
}

/// A model and its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LytModel {
    /// The model. Layouts of cutscenes call a room that isn't there `****`.
    pub model: ResRef,
    /// Where it stands in the area.
    pub position: Vec3,
}

impl Lyt {
    /// Reads a layout (K1 0x005de900).
    ///
    /// The file also lists the doors, but the original has no use for them.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't a layout or ends too early.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let error = |problem: String| FormatError { format: "LYT", offset: 0, problem: problem.into() };
        let text = CodePage::Western.decode(bytes);
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        if !lines.any(|line| line == "beginlayout") {
            return Err(error("no line says beginlayout".into()));
        }
        let mut layout = Self::default();
        for models in [&mut layout.rooms, &mut layout.tracks, &mut layout.obstacles] {
            let count = lines.next().ok_or_else(|| error("the layout doesn't end".into()))?;
            if count == "donelayout" {
                break;
            }
            for _ in 0..count.split_ascii_whitespace().nth(1).map_or(0, scan::int) {
                let line = lines.next().ok_or_else(|| error(format!("fewer lines than `{count}` says")))?;
                let mut words = line.split_ascii_whitespace();
                let model = words.next().and_then(ResRef::new);
                let model = model.ok_or_else(|| error(format!("`{line}` doesn't start with a model")))?;
                models.push(LytModel { model, position: Vec3::from_array(scan::floats(&mut words)) });
            }
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    const RACE: &str = "#MAXLAYOUT ASCII\r\nfiledependancy m17.max\r\nbeginlayout\r\n   roomcount 2\r\n      M17mg_01a 100.5 -2 0.0\r\n\
        \x20     **** 0 0 0\r\n   trackcount 1\r\n      m17mg_mgt01 1 2 3\r\n   obstaclecount 0\r\n   doorhookcount 1\r\n\
        \x20     m17mg_01a door 0 1 2 3 1 0 0 0\r\ndonelayout\r\n";

    #[test]
    fn rooms_tracks_and_obstacles() -> Result<()> {
        let layout = Lyt::read(RACE.as_bytes())?;
        let model = |name, x, y, z| LytModel { model: ResRef::new(name).expect("short"), position: Vec3::new(x, y, z) };
        assert_eq!(layout.rooms, [model("m17mg_01a", 100.5, -2.0, 0.0), model("****", 0.0, 0.0, 0.0)]);
        assert_eq!(layout.tracks, [model("m17mg_mgt01", 1.0, 2.0, 3.0)]);
        assert_eq!(layout.obstacles, []);
        Ok(())
    }

    #[test]
    fn refuses_what_is_no_layout() {
        assert!(Lyt::read(b"").is_err());
        assert!(Lyt::read(b"beginlayout\nroomcount 2\nroom 0 0 0\n").is_err(), "one of two rooms");
        assert!(Lyt::read(b"beginlayout\nroomcount 1\na_name_that_is_too_long 0 0 0\ndonelayout").is_err());
        assert!(Lyt::read(b"beginlayout\nroomcount 0\ndonelayout").is_ok());
    }

    #[test]
    fn survives_damage() {
        let size = |layout: Lyt| 1 + 28 * (layout.rooms.len() + layout.tracks.len() + layout.obstacles.len());
        damage(RACE.as_bytes(), |bytes| Lyt::read(bytes).ok().map(size));
    }
}
