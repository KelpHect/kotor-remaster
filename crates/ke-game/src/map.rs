//! The map of the area: how it lies on the ground, what the party has seen of it, and the notes on it.

use ke_formats::gff::{Gender, LocString};
use ke_formats::objects::Utw;
use ke_formats::{Game, ResRef, area};
use ke_frame::{MapNoteView, MapView, ObjectId};
use ke_math::real::atan2;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;
use ke_script::Action;

use crate::ambience::header;
use crate::content::Content;
use crate::object::Object;
use crate::party;
use crate::script::{Ctx, Table};
use crate::world::World;

/// What the party has seen of an area.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Explored {
    /// One bit for each corner of the cells of the map, row by row. Empty when the area has no map.
    pub corners: Vec<u32>,
}

/// What only waypoints have.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Waypoint {
    /// What stands on the map there.
    pub note: Option<Note>,
}

/// A note on the map.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "MapNote")]
pub struct Note {
    /// The words.
    pub text: LocString,
    /// Whether it is there already. Scripts put it there.
    pub is_shown: bool,
}

impl Waypoint {
    /// What an area says about a waypoint.
    pub(crate) fn read(from: &Utw) -> Self {
        let note = || Note { text: from.map_note.clone(), is_shown: from.map_note_enabled };
        Self { note: from.has_map_note.then(note) }
    }
}

impl Explored {
    /// A map that nobody has seen, or as it was when the game was saved. It has to be the same map for that
    /// (K1 0x00578fc0).
    pub(crate) fn new(world: &World, content: &Content, saved: Option<&area::Explored>) -> Self {
        let Some(chart) = Chart::of(world, content) else { return Self::default() };
        let [columns, rows] = chart.cells;
        let mut corners = vec![0; ((columns + 1) * (rows + 1) / 32 + 1) as usize];
        if let Some(saved) = saved.filter(|saved| [saved.columns, saved.rows] == chart.cells) {
            let words = saved.seen.as_chunks::<4>().0;
            if words.len() == corners.len() {
                corners = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
            }
        }
        Self { corners }
    }

    fn has(&self, corner: usize) -> bool {
        self.corners.get(corner / 32).is_some_and(|word| word >> (corner % 32) & 1 != 0)
    }

    fn see(&mut self, corner: usize) {
        if let Some(word) = self.corners.get_mut(corner / 32) {
            *word |= 1 << (corner % 32);
        }
    }
}

/// How many columns and rows of cells hide a map for which the area says how many columns it wants. The games have
/// pictures of different sizes (K1 0x00578c60, K2 0x005f6b90).
pub(crate) fn cells(game: Game, columns: i32) -> [i32; 2] {
    const MOST_COLUMNS: i32 = 88;
    let columns = columns.min(MOST_COLUMNS);
    let rows = match game {
        Game::K1 => f64::from(columns) * f64::from(0.581_818_16_f32),
        Game::K2 => f64::from(columns) * 294.0 / 588.0,
    };
    [columns, (rows as i32).max(1)]
}

/// How the map lies on the area (K1 0x00578c60, K2 0x005f6b90).
struct Chart {
    /// How wide and how tall it is. Places on it are counted from its upper left corner, the edges included.
    size: [i32; 2],
    /// How many columns and rows of cells hide what nobody has seen.
    cells: [i32; 2],
    /// How the area is turned on it.
    rotation: i32,
    /// How many metres one of its units is, across and down.
    scale: Vec2,
    /// What lies in its corner, in metres.
    corner: Vec2,
}

impl Chart {
    /// The map of the area, if it has one: a picture and enough numbers about it.
    fn of(world: &World, content: &Content) -> Option<Self> {
        let map = header(world, content)?.map.as_ref()?;
        if map.columns == 0 || !content.has_texture(picture(world)?) {
            return None;
        }
        let size = match content.game() {
            Game::K1 => [440, 256],
            Game::K2 => [588, 294],
        };
        let place = |share: f32, size: i32| (f64::from(share) * f64::from(size) + 0.5).floor() as i32;
        let [from, to] = map.map_points.map(|point| [place(point.x, size[0]), place(point.y, size[1])]);
        let [start, end] = map.world_points.map(|point| turned(point, map.rotation));
        let scale = |start: f32, end: f32, axis: usize| {
            ((f64::from(end) - f64::from(start)) / f64::from(to[axis] - from[axis])) as f32
        };
        let scale = Vec2::new(scale(start.x, end.x, 0), scale(start.y, end.y, 1));
        let corner =
            |start: f32, scale: f32, axis: usize| (f64::from(start) - f64::from(from[axis]) * f64::from(scale)) as f32;
        let corner = Vec2::new(corner(start.x, scale.x, 0), corner(start.y, scale.y, 1));
        Some(Self { size, cells: cells(content.game(), map.columns), rotation: map.rotation, scale, corner })
    }

    /// Where a point of the area is on the map, unless it is outside of it (K1 0x00578e00).
    fn place(&self, point: Vec3) -> Option<[i32; 2]> {
        let point = turned(point.truncate(), self.rotation);
        let place = |point: f32, corner: f32, scale: f32| {
            ((f64::from(point) - f64::from(corner)) / f64::from(scale) + 0.5) as i64
        };
        let x = place(point.x, self.corner.x, self.scale.x);
        let y = place(point.y, self.corner.y, self.scale.y);
        let is_on_it = (0..=self.size[0].into()).contains(&x) && (0..=self.size[1].into()).contains(&y);
        is_on_it.then_some([x as i32, y as i32])
    }

    /// The number of the corner of a cell that is next to a place (K1 0x00578f10).
    fn corner(&self, place: [i32; 2]) -> usize {
        let nearest = |axis: usize| {
            let cell = f64::from(self.size[axis]) / f64::from(self.cells[axis]);
            (f64::from(place[axis]) / cell + 0.5) as usize
        };
        nearest(0) + nearest(1) * (self.cells[0] + 1) as usize
    }

    /// Shows the corners around a point, so many cells far (K1 0x005792d0).
    fn show(&self, explored: &mut Explored, around: Vec3, radius: i32) {
        let Some(place) = self.place(around) else { return };
        // From that size on everything is in reach.
        let radius = radius.min(self.cells[0] + self.cells[1]);
        let step = |place: i32, by: i32, axis: usize| {
            (place + by * (self.size[axis] / self.cells[axis])).clamp(0, self.size[axis])
        };
        for across in -radius..=radius {
            let rest = radius - across.abs();
            for down in -rest..=rest {
                explored.see(self.corner([step(place[0], across, 0), step(place[1], down, 1)]));
            }
        }
    }

    /// By how many degrees the area is turned on it, against the clock (K1 0x00578ed0).
    fn turn(&self) -> u16 {
        match self.rotation {
            1 => 180,
            2 => 90,
            3 => 270,
            _ => 0,
        }
    }
}

/// The name of the picture of the area.
fn picture(world: &World) -> Option<ResRef> {
    ResRef::new(&format!("lbl_map{}", world.area.name))
}

/// Turns a point of the area to the sides of the map.
fn turned(point: Vec2, rotation: i32) -> Vec2 {
    match rotation {
        1 => -point,
        2 => Vec2::new(point.y, -point.x),
        3 => Vec2::new(-point.y, point.x),
        _ => point,
    }
}

/// Shows on the map what is around the members of the party. That comes before anybody has his turn (K1 0x004b4e80).
pub(crate) fn explore(world: &mut World, content: &Content) {
    if world.area.explored.corners.is_empty() {
        return;
    }
    let Some(chart) = Chart::of(world, content) else { return };
    let placed = world.objects.placed();
    let members = world.party.members().iter().filter(|member| placed.contains(member));
    for place in members.filter_map(|member| world.objects.get(*member)).map(Object::position) {
        chart.show(&mut world.area.explored, place, 1);
    }
}

/// What the screens show of the map.
pub(crate) fn view(world: &World, content: &Content) -> MapView {
    let explored = &world.area.explored;
    let chart = Chart::of(world, content).filter(|_| !explored.corners.is_empty());
    let (way_home, refusal) = (world.party.way_home, party::choice::why_not_home(world, content.game()));
    let mut view = MapView {
        area: header(world, content).map(|area| content.phrase(&area.name, Gender::Male)).unwrap_or_default(),
        is_jammed: world.party.is_map_jammed,
        choice_refusal: refusal,
        way_home: u32::try_from(way_home.label).ok().filter(|label| *label != 0),
        way_home_question: u32::try_from(way_home.question).ok().filter(|_| way_home.is_open && refusal.is_none()),
        ..MapView::default()
    };
    let Some(chart) = chart else { return view };
    let [columns, rows] = chart.cells;
    view.picture = picture(world).map(|name| name.to_string());
    view.cells = [columns as u32, rows as u32];
    view.seen = (0..((columns + 1) * (rows + 1)) as usize).map(|corner| explored.has(corner)).collect();
    // The original adds each note before the others (K1 0x00692c70).
    let waypoints = world.objects.placed().iter().rev().filter_map(|id| world.objects.get(*id));
    view.notes = waypoints
        .filter_map(|object| {
            let note = object.waypoint()?.note.as_ref().filter(|note| note.is_shown)?;
            let place = chart.place(object.position()).filter(|place| explored.has(chart.corner(*place)))?;
            Some(MapNoteView { object: object.id(), place, text: content.phrase(&note.text, Gender::Male) })
        })
        .collect();
    let members = world.party.members().iter().map(|member| world.objects.get(*member));
    view.members = members.map(|member| chart.place(member?.position())).collect();
    view.turn = chart.turn();
    let ahead = world.objects.get(world.party.leader()).map_or(Vec3::X, |leader| leader.orientation);
    let heading = atan2(ahead.y.into(), ahead.x.into()).to_degrees() as f32;
    view.heading = (heading + f32::from(view.turn)).rem_euclid(360.0);
    view
}

pub(crate) fn register(table: &mut Table) {
    // K1 0x00547240.
    table.add(Action::RevealMap, |ctx: &mut Ctx<'_>, around: Vec3, radius: i32| {
        const EVERYTHING: i32 = -1;
        let Some(chart) = Chart::of(ctx.world, ctx.content) else { return };
        let explored = &mut ctx.world.area.explored;
        if radius == EVERYTHING {
            explored.corners.fill(u32::MAX);
        } else {
            chart.show(explored, around, radius);
        }
    });
    // A waypoint without a note gets none (K1 0x0054b460).
    table.add(Action::SetMapPinEnabled, |ctx: &mut Ctx<'_>, waypoint: ObjectId, is_shown: bool| {
        let waypoint = ctx.world.objects.get_mut(waypoint).and_then(Object::waypoint_mut);
        if let Some(note) = waypoint.and_then(|waypoint| waypoint.note.as_mut()) {
            note.is_shown = is_shown;
        }
    });
    // Neither game does anything (K1 0x00409eb0).
    table.add(Action::ExploreAreaForPlayer, |_: &mut Ctx<'_>| {});
    table.k2(Action::DisableMap, |ctx: &mut Ctx<'_>, jammed: bool| ctx.world.party.is_map_jammed = jammed);
}
