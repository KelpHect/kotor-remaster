use ke_assets::{Assets, Handle, Hold, Priority, Texture};
use ke_formats::{Lyt, ResRef, ResType};
use ke_math::Affine3;

use super::figure::{Figure, PartRow};
use crate::rows::Table;

/// The rooms of an area.
#[derive(Debug, Default)]
pub(crate) struct Area {
    name: ResRef,
    rooms: Vec<Figure>,
    /// What shiny surfaces reflect.
    surroundings: Option<Hold<Texture>>,
}

impl Area {
    /// The area with this layout. One without a layout has no rooms.
    pub(crate) fn open(name: ResRef, assets: &Assets) -> Self {
        let rooms = layout(name, assets).rooms;
        // Layouts of cutscenes have rooms that aren't there.
        let rooms = rooms.iter().filter(|room| room.model.as_str() != "****");
        let figure = |room: &ke_formats::LytModel| {
            Figure::new(assets, room.model.as_str(), Affine3::from_translation(room.position), 0)
        };
        Self { name, rooms: rooms.map(figure).collect(), surroundings: None }
    }

    /// Keeps the picture that shiny surfaces reflect.
    pub(crate) fn hold_surroundings(&mut self, texture: Option<Handle<Texture>>, assets: &Assets) {
        if self.surroundings.as_ref().map(Hold::handle) != texture {
            self.surroundings = texture.map(|texture| assets.hold(texture, Priority::Now));
        }
    }

    pub(crate) fn name(&self) -> ResRef {
        self.name
    }

    pub(crate) fn figures(&self) -> impl Iterator<Item = &Figure> {
        self.rooms.iter()
    }

    pub(crate) fn figures_mut(&mut self) -> impl Iterator<Item = &mut Figure> {
        self.rooms.iter_mut()
    }

    pub(crate) fn leave(&mut self, parts: &mut Table<PartRow>) {
        self.rooms.iter_mut().for_each(|room| room.leave(parts));
    }
}

fn layout(name: ResRef, assets: &Assets) -> Lyt {
    if name.is_empty() {
        return Lyt::default();
    }
    let Some(file) = assets.layers().find(name.as_str(), ResType::LYT) else {
        ke_log::warn!("the area {name} has no layout");
        return Lyt::default();
    };
    let layout = file.read().map_err(|error| error.to_string());
    layout.and_then(|bytes| Lyt::read(&bytes).map_err(|error| error.to_string())).unwrap_or_else(|error| {
        ke_log::error!("the layout of {name}: {error}");
        Lyt::default()
    })
}
