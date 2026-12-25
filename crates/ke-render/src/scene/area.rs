use std::cmp::Reverse;
use std::collections::HashMap;

use ke_anim::Moment;
use ke_assets::{Handle, Hold, Material, Priority, Texture};
use ke_formats::{FormatError, Lyt, ResRef, ResType, Vis};
use ke_math::{Affine3, Vec3};

use super::Stock;
use super::figure::{Figure, FigureId, Piece, Stance};

/// The rooms of an area, and which of them can be seen.
#[derive(Debug, Default)]
pub(crate) struct Area {
    name: ResRef,
    rooms: Vec<Room>,
    /// The rooms in which nothing is hidden, the one with the player first.
    active: Vec<usize>,
    /// The one with the player.
    current: ResRef,
    /// The solid parts of these rooms in the order in which they are drawn.
    solid: Vec<Piece>,
    /// What shiny surfaces reflect.
    surroundings: Option<Hold<Texture>>,
}

#[derive(Debug)]
struct Room {
    figure: Figure,
    position: Vec3,
    /// The other rooms that can be seen from it. Empty when the area doesn't say it.
    seen: Vec<usize>,
    /// The smallest and the largest coordinates of its solid parts.
    bounds: [Vec3; 2],
}

impl Area {
    /// The area with this layout. One without a layout has no rooms.
    pub(crate) fn open(name: ResRef, stock: &mut Stock) -> Self {
        let layout: Lyt = read(name, ResType::LYT, Lyt::read, stock).unwrap_or_default();
        // Layouts of cutscenes have rooms that aren't there.
        let there = layout.rooms.iter().filter(|room| room.model.as_str() != "****");
        let mut rooms: Vec<Room> = there
            .map(|room| Room {
                figure: Figure::room(room.model, stock),
                position: room.position,
                seen: Vec::new(),
                bounds: NOWHERE,
            })
            .collect();
        let sight: Vis = read(name, ResType::VIS, Vis::read, stock).unwrap_or_default();
        for (from, to) in sight.pairs {
            let find = |name: ResRef| rooms.iter().position(|room| room.figure.dress().model == name);
            let (Some(from), Some(to)) = (find(from), find(to)) else { continue };
            if !rooms[from].seen.contains(&to) {
                rooms[from].seen.push(to);
                rooms[to].seen.push(from);
            }
        }
        let active = (0..rooms.len()).collect();
        Self { name, rooms, active, ..Self::default() }
    }

    pub(crate) fn name(&self) -> ResRef {
        self.name
    }

    /// Keeps the picture that shiny surfaces reflect.
    pub(crate) fn hold_surroundings(&mut self, texture: Option<Handle<Texture>>, stock: &Stock) {
        if self.surroundings.as_ref().map(Hold::handle) != texture {
            self.surroundings = texture.map(|texture| stock.assets.hold(texture, Priority::Now));
        }
    }

    /// Takes in that models or textures were loaded, changed or went away.
    pub(crate) fn update(&mut self, stock: &mut Stock) {
        for room in &mut self.rooms {
            room.figure.update(stock);
            room.bounds = room.measure();
        }
        self.sort(stock);
    }

    /// Hides what can't be seen from a room (K1 0x0046d070). Without a room, or when the area doesn't say what can be seen,
    /// nothing is hidden.
    pub(crate) fn go_to(&mut self, room: ResRef, stock: &Stock) {
        if self.current == room {
            return;
        }
        self.current = room;
        let place = self.rooms.iter().position(|it| it.figure.dress().model == room);
        self.active = match place {
            Some(place) if self.rooms.iter().any(|room| !room.seen.is_empty()) => {
                std::iter::once(place).chain(self.rooms[place].seen.iter().copied()).collect()
            }
            _ => (0..self.rooms.len()).collect(),
        };
        self.sort(stock);
    }

    /// Moves what moves in the rooms.
    pub(crate) fn pose(&mut self, moment: Moment, rooms: &[ke_frame::Room], stock: &mut Stock) {
        for (index, room) in self.rooms.iter_mut().enumerate() {
            let place = Affine3::from_translation(room.position);
            let model = room.figure.dress().model;
            let motions = rooms.iter().find(|room| room.model == model).map_or(&[][..], |room| &room.motions);
            let before = stock.lamps.len();
            room.figure.pose(&Stance { motions, ..Stance::at(place, moment) }, stock);
            // The lamps of rooms that are hidden are off.
            if !self.active.contains(&index) {
                stock.lamps.truncate(before);
            }
        }
    }

    /// Whether something at a point is in a room that isn't hidden (K1 0x0046ce70). What is in no room at all can always be
    /// seen.
    pub(crate) fn shows(&self, point: Vec3) -> bool {
        let is_at = |room: &Room| {
            let [low, high] = room.bounds;
            (low.x..=high.x).contains(&point.x) && (low.y..=high.y).contains(&point.y)
        };
        self.active.iter().any(|room| is_at(&self.rooms[*room])) || !self.rooms.iter().any(is_at)
    }

    /// The height of the lowest solid part that isn't hidden.
    pub(crate) fn lowest(&self) -> f32 {
        self.active.iter().map(|room| self.rooms[*room].bounds[0].z).fold(f32::INFINITY, f32::min)
    }

    /// Whether this is a room, and if so, whether it isn't hidden.
    pub(crate) fn shows_room(&self, figure: FigureId) -> Option<bool> {
        let place = self.rooms.iter().position(|room| room.figure.id() == figure)?;
        Some(self.active.contains(&place))
    }

    /// The solid parts of the rooms that aren't hidden, in the order in which they are drawn.
    pub(crate) fn solid_pieces(&self) -> &[Piece] {
        &self.solid
    }

    pub(crate) fn rooms(&self) -> impl Iterator<Item = &Figure> {
        self.rooms.iter().map(|room| &room.figure)
    }

    pub(crate) fn rooms_mut(&mut self) -> impl Iterator<Item = &mut Figure> {
        self.rooms.iter_mut().map(|room| &mut room.figure)
    }

    pub(crate) fn leave(&mut self, stock: &mut Stock) {
        self.rooms.iter_mut().for_each(|room| room.figure.leave(stock));
    }

    /// Puts the solid parts into the order of the original: first the background, then by the mean alpha of their textures, solid
    /// ones first, and last what has no texture (K1 0x0046bdf0, 0x00455710, 0x0041e9c0). Textures with the same mean follow
    /// each other as they were made. It counts, because surfaces that let something shine through hide what is drawn behind them
    /// later.
    fn sort(&mut self, stock: &Stock) {
        let handle = |name: ResRef| stock.assets.handle::<Texture>(name.as_str());
        let mut made = HashMap::new();
        for (model, _) in self.rooms.iter().filter_map(|room| room.figure.loaded()) {
            for texture in model.asset.meshes.iter().filter_map(|mesh| mesh.material.texture) {
                let next = made.len();
                made.entry(handle(texture)).or_insert(next);
            }
        }
        let turn = |look: &Material| {
            let texture = look.texture.map(handle).and_then(|handle| Some((handle, stock.textures.get(handle)?)));
            match texture {
                _ if look.background => Turn::Background,
                Some((handle, texture)) => Turn::Textured {
                    // The bits of numbers from 0 up are in the order of the numbers.
                    alpha: Reverse(texture.asset.alpha_mean.max(0.0).to_bits()),
                    made: made[&handle],
                },
                None => Turn::Plain,
            }
        };
        let mut solid = Vec::new();
        for room in self.active.iter().map(|room| &self.rooms[*room]) {
            let Some((model, skeleton)) = room.figure.loaded() else { continue };
            let nodes = &skeleton.model().nodes;
            let depth = |node: u32| std::iter::successors(Some(node as usize), |node| nodes[*node].parent).count();
            let mut pieces: Vec<_> =
                room.figure.solid_pieces().map(|(mesh, piece)| (&model.asset.meshes[mesh], piece)).collect();
            // Within a room the original goes from one level of the tree to the next (K1 0x00453f10).
            pieces.sort_by_key(|(mesh, _)| depth(mesh.node));
            solid.extend(pieces.into_iter().map(|(mesh, piece)| (turn(&mesh.material), piece)));
        }
        solid.sort_by_key(|(turn, _)| *turn);
        self.solid = solid.into_iter().map(|(_, piece)| piece).collect();
    }
}

/// When a solid part of a room is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Background,
    Textured {
        alpha: Reverse<u32>,
        made: usize,
    },
    /// Without a texture.
    Plain,
}

impl Room {
    /// Finds out where its solid parts are.
    fn measure(&self) -> [Vec3; 2] {
        let Some((model, skeleton)) = self.figure.loaded() else { return NOWHERE };
        let solid = self.figure.solid_pieces().map(|(mesh, _)| &model.asset.meshes[mesh]);
        solid.filter(|mesh| !mesh.material.background).fold(NOWHERE, |[low, high], mesh| {
            let to_area = Affine3::from_translation(self.position) * place_at_rest(skeleton, mesh.node as usize);
            let middle = to_area.transform_point3(mesh.bounds.center());
            let half = (mesh.bounds.max - mesh.bounds.min) * 0.5;
            let axes = to_area.matrix3;
            let half = (axes.x_axis * half.x).abs() + (axes.y_axis * half.y).abs() + (axes.z_axis * half.z).abs();
            [low.min(middle - half), high.max(middle + half)]
        })
    }
}

/// The bounds of nothing.
const NOWHERE: [Vec3; 2] = [Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)];

/// Where a node was made, in the space of its model.
fn place_at_rest(skeleton: &ke_anim::Skeleton, node: usize) -> Affine3 {
    let nodes = &skeleton.model().nodes;
    let own = |node: usize| Affine3::from_rotation_translation(nodes[node].orientation, nodes[node].position);
    let above = std::iter::successors(nodes[node].parent, |node| nodes[*node].parent);
    above.fold(own(node), |place, parent| own(parent) * place)
}

/// Reads a file of an area. Without it, or when it is broken, there is a line in the log.
fn read<T>(name: ResRef, kind: ResType, read: impl Fn(&[u8]) -> Result<T, FormatError>, stock: &Stock) -> Option<T> {
    if name.is_empty() {
        return None;
    }
    let Some(file) = stock.assets.layers().find(name.as_str(), kind) else {
        ke_log::warn!("the area {name} has no {kind}");
        return None;
    };
    let content = file.read().map_err(|error| error.to_string());
    content
        .and_then(|bytes| read(&bytes).map_err(|error| error.to_string()))
        .inspect_err(|error| ke_log::error!("{name}.{kind}: {error}"))
        .ok()
}
