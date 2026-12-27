use std::sync::Arc;
use std::time::Instant;

use ke_assets::Layers;
use ke_formats::ResRef;
use ke_jobs::{Background, Requests};

use super::AreaLight;
use super::grid::LightGrid;
use super::places::{ProbePlace, find_places};
use super::rooms::Rooms;
use crate::RenderError;
use crate::sky::{AreaSky, Place};

/// Finds out about the area that the player is in, on a thread of its own, because that takes longer than a frame.
#[derive(Debug)]
pub(super) struct Survey {
    background: Background,
    asked: Requests<Knowledge>,
    /// The area, and where its files came from.
    area: Option<(ResRef, Arc<Layers>)>,
}

/// What the Remaster knows of an area besides what the game draws.
#[derive(Debug, Default)]
pub(super) struct Knowledge {
    pub(super) light: AreaLight,
    pub(super) grid: Option<LightGrid>,
    pub(super) probes: Vec<ProbePlace>,
    /// The sky of ours, where it has one.
    pub(super) sky: Option<Place>,
}

impl Knowledge {
    fn of(layers: &Layers, area: ResRef) -> Self {
        let start = Instant::now();
        let rooms = Rooms::read(layers, area);
        let light = AreaLight::read(layers, area, &rooms);
        let sky = AreaSky::read(layers, area).map(|(sky, planet)| Place::new(sky, planet, &light));
        let known = Self { grid: LightGrid::new(&rooms, &light), probes: find_places(layers, area), light, sky };
        ke_log::debug!("the light of {area} is known after {} ms", start.elapsed().as_millis());
        known
    }
}

impl Survey {
    pub(super) fn new() -> Result<Self, RenderError> {
        let background = Background::new(1).map_err(RenderError::Thread)?;
        // The player waits for the area.
        background.hurry();
        Ok(Self { asked: background.requests(), background, area: None })
    }

    /// Says what is known of an area, once when that changes: nothing on entering it, and everything some frames later. The
    /// files may be other ones too, when somebody edits them.
    pub(super) fn enter(&mut self, layers: &Arc<Layers>, area: ResRef) -> Option<Knowledge> {
        if self.area.as_ref().is_some_and(|(known, from)| *known == area && Arc::ptr_eq(from, layers)) {
            return self.asked.take_ready();
        }
        let is_other_area = self.area.as_ref().is_none_or(|(known, _)| *known != area);
        self.area = Some((area, layers.clone()));
        self.asked = self.background.requests();
        let layers = layers.clone();
        self.asked.ask(move || Knowledge::of(&layers, area));
        is_other_area.then(Knowledge::default)
    }

    /// Whether everything is known.
    pub(super) fn is_complete(&self) -> bool {
        self.asked.is_empty()
    }
}
