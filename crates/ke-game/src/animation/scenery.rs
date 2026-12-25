use ke_formats::{Lyt, ResId, ResRef, ResType};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use super::Play;
use crate::content::Content;
use crate::script::{Ctx, Table};

/// The clips that play on the rooms of the area. No saved game knows of them: they begin anew with every visit.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Scenery {
    /// The step in which the area was opened.
    since: u64,
    /// The loops that scripts have begun, each with the model of its room.
    begun: Vec<(ResRef, Play)>,
    /// The room from which the player sees the area.
    seen_from: ResRef,
}

impl Scenery {
    pub(crate) fn new(since: u64) -> Self {
        Self { since, ..Self::default() }
    }

    /// The model of the room from which the player sees the area: that in which the leader of the party stands. Where no
    /// room is, it stays the last one (K1 0x005ee860).
    pub fn seen_from(&self) -> ResRef {
        self.seen_from
    }

    pub(super) fn see_from(&mut self, place: Vec3, area: ResRef, content: &Content) {
        let floor = content.ground().and_then(|ground| ground.floor(place.truncate()));
        let layout = content.get::<Lyt>(ResId::new(area, ResType::LYT));
        if let Some(room) = floor.zip(layout).and_then(|(floor, layout)| layout.rooms.get(floor.room)) {
            self.seen_from = room.model;
        }
    }

    /// The loops of a room, by its model. It doesn't have to have all of these clips.
    pub fn plays(&self, room: ResRef) -> impl Iterator<Item = Play> {
        /// Every room begins with these (K1 0x00607610).
        const LOOPS: [&str; 3] = ["animloop1", "animloop2", "animloop3"];
        let own = LOOPS.into_iter().filter_map(ResRef::new).map(|clip| endless(clip, self.since));
        own.chain(self.begun.iter().filter(move |(name, _)| *name == room).map(|(_, play)| *play))
    }
}

fn endless(clip: ResRef, since: u64) -> Play {
    Play {
        clip,
        since,
        from: 0.0,
        speed: 1.0,
        looping: true,
        overlay: true,
        blend: 0.0,
        weight: 1.0,
        fade: None,
        cut: None,
        length: 0.0,
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::PlayRoomAnimation, play_room_animation);
}

/// Begins the loop of a room that has this number (K1 0x00540dd0, 0x00646180).
fn play_room_animation(ctx: &mut Ctx<'_>, room: Text, number: i32) {
    let Some(room) =
        ResRef::from_bytes(room.as_bytes()).filter(|room| has_room(ctx.content, ctx.world.area.name, *room))
    else {
        return;
    };
    let Some(clip) = ResRef::new(&format!("scriptloop{:02}", number as u16)) else { return };
    let since = ctx.world.clock.step();
    let begun = &mut ctx.world.area.scenery.begun;
    if !begun.iter().any(|(name, play)| *name == room && play.clip == clip) {
        begun.push((room, endless(clip, since)));
    }
}

fn has_room(content: &Content, area: ResRef, room: ResRef) -> bool {
    let layout = content.get::<Lyt>(ResId::new(area, ResType::LYT));
    layout.is_some_and(|layout| layout.rooms.iter().any(|known| known.model == room))
}
