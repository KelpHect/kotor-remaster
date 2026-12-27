use ke_formats::Game;
use ke_frame::{Command, GalaxyMapView, PlanetCommand, Stage, StageCamera, StageClip, StageModel, VisitView};

use super::leaves;
use crate::{Direction, Look, Screen, Sound, Ui, color};

/// The galaxy map, on which the player chooses where the ship goes (K1 0x00695180, K2 0x008973d0).
#[derive(Debug, Default)]
pub struct GalaxyMap {
    /// For how long it has been open, in seconds.
    seconds: f32,
    /// The planet that is shown from near by, and for how long.
    shown: Option<(u8, f32)>,
}

/// How many planets the original knows. The table of K1 has one more, but the map has no place for it.
const PLANETS: u8 = 16;
/// K2: what the player reads who wants to travel to where he is.
const ALREADY_THERE: u32 = 125629;

impl Screen for GalaxyMap {
    fn look(&self) -> Look {
        Look {
            layout: "galaxymap",
            first: "BTN_ACCEPT",
            fleeting: &["BTN_ACCEPT", "BTN_BACK"],
            backdrop: Some("map"),
            boxes: Some(color::BLUE_FRAME),
            stops_game: true,
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(VisitView::GalaxyMap(map)) = ui.game.visit.as_deref() else {
            // K1 0x0062d1d0.
            ui.play(Sound::CLOSE);
            return ui.close();
        };
        if ui.is_first {
            // K1 0x0062d040.
            ui.play(Sound::OPEN);
        }
        self.show_planets(ui, map);
        if ui.pressed("BTN_ACCEPT") {
            match ui.game() {
                Game::K2 if map.chosen == map.start => {
                    let text = ui.string(ALREADY_THERE);
                    ui.tell(text);
                }
                Game::K2 if !is_open(map, map.chosen) => tell_why_closed(ui, map.chosen),
                _ => ui.command(Command::Planet(PlanetCommand::Travel)),
            }
        }
        if leaves(ui, Some("BTN_BACK")) {
            ui.command(Command::Planet(PlanetCommand::Close));
        }
    }
}

impl GalaxyMap {
    /// Fills everything from `planetary.2da`, whose rows are the planets, and lets the player choose one.
    fn show_planets(&mut self, ui: &mut Ui, map: &GalaxyMapView) {
        let Some(table) = ui.table("planetary") else { return };
        let [tags, icons, names, texts, models] =
            ["guitag", "icon", "name", "description", "model"].map(|name| table.column(name));
        let mut chosen = map.chosen;
        let mut step = None;
        for tag in ["BTN_ACCEPT", "BTN_BACK"] {
            step = ui.beyond(tag).or(step);
        }
        for row in 0..PLANETS {
            let Some(tag) = table.text(row.into(), tags) else { continue };
            if map.planets.get(usize::from(row)).is_none_or(|planet| !planet.is_known) {
                ui.hide(tag);
                continue;
            }
            ui.picture(tag, table.text(row.into(), icons).unwrap_or_default());
            if let Some(name) = table.int(row.into(), names) {
                let name = ui.string(name as u32);
                ui.name(tag, name);
            }
            step = ui.beyond(tag).or(step);
            // The game of K1 refuses one where the party can't go (0x006935a0, 0x00563b60).
            if ui.pressed(tag) {
                chosen = Some(row);
            }
        }
        if let (Some(direction), Some(start)) = (step, chosen) {
            // From the last one it goes on to the first (K1 0x00694ca0, 0x00694bf0, K2 0x00898690, 0x008987a0).
            let count = map.planets.len() as i32;
            let way = if matches!(direction, Direction::Up | Direction::Left) { -1 } else { 1 };
            let mut ways = (1..count).map(|step| (i32::from(start) + way * step).rem_euclid(count) as u8);
            let game = ui.game();
            let can_choose = |row: &u8| match game {
                Game::K1 => is_open(map, Some(*row)),
                Game::K2 => map.planets[usize::from(*row)].is_known,
            };
            chosen = ways.find(can_choose).or(chosen);
            ui.play(Sound::ENTER);
        }
        if let Some(planet) = chosen.filter(|_| chosen != map.chosen) {
            ui.command(Command::Planet(PlanetCommand::Choose(planet)));
        }

        self.seconds += ui.seconds;
        let clip = StageClip { name: "default".into(), seconds: self.seconds, looping: true, ..StageClip::default() };
        ui.stage("3D_PlanetDisplay", stage("galaxy", vec![clip]));
        let (mut name, mut text) = ("".into(), "".into());
        if let Some(planet) = map.chosen {
            let row = planet.into();
            if let Some(tag) = table.text(row, tags) {
                ui.light(tag);
            }
            [name, text] =
                [names, texts].map(|column| table.int(row, column).map_or("".into(), |text| ui.string(text as u32)));
            let seconds = match self.shown {
                Some((shown, seconds)) if shown == planet => seconds + ui.seconds,
                _ => 0.0,
            };
            self.shown = Some((planet, seconds));
            // K1 0x006933a0.
            if let Some(model) = table.text(row, models) {
                let clips = [("zoomin", false), ("rotate", true)];
                let clips =
                    clips.map(|(name, looping)| StageClip { name: name.into(), seconds, looping, follows: looping });
                ui.stage("3D_PlanetModel", stage(model, clips.to_vec()));
            }
        }
        ui.text("LBL_PLANETNAME", name);
        ui.text("LBL_DESC", text);
    }
}

/// Whether the party can travel to a planet.
fn is_open(map: &GalaxyMapView, planet: Option<u8>) -> bool {
    planet.and_then(|row| map.planets.get(usize::from(row))).is_some_and(|planet| planet.is_known && planet.is_open)
}

/// K2: tells why nobody can travel to a planet, if there is a reason (0x00898010).
fn tell_why_closed(ui: &mut Ui, planet: Option<u8>) {
    let reason = ui.table("planetary").zip(planet).and_then(|(table, planet)| {
        let reason = table.int(planet.into(), table.column("lockedoutreason"))?;
        u32::try_from(reason).ok()
    });
    if let Some(reason) = reason {
        let reason = ui.string(reason);
        ui.tell(reason);
    }
}

/// A model that brings its own camera.
fn stage(model: &str, clips: Vec<StageClip>) -> Stage {
    Stage {
        models: vec![StageModel { model: model.into(), clips, ..StageModel::default() }],
        camera: StageCamera {
            node: "camerahook".into(),
            field_of_view: f32::from_bits(0x41b5_ced9),
            ..StageCamera::default()
        },
    }
}
