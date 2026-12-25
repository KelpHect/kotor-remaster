//! What everybody does while somebody talks: gestures, looks, turning to each other, weapons put away, and models that lend
//! their clips to the actors of a cutscene.
//!
//! The original does this on the side of the picture, but all of it follows from the file and the world alone
//! (K1 0x00631d80).

use ke_formats::ResRef;
use ke_formats::dlg::{Dlg, DlgAnimation, DlgNode};
use ke_frame::ObjectId;
use ke_math::{Quat, Vec3, real};
use ke_reflect::Reflect;

use super::named;
use crate::animation::{self, Animation};
use crate::combat;
use crate::content::Content;
use crate::world::World;

/// What the participants of a conversation do.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "DialogueStage")]
pub(super) struct Stage {
    /// Who speaks. Nobody before the first line.
    pub speaker: ObjectId,
    /// Whom it is said to.
    pub listener: ObjectId,
    /// Both of the line before.
    before: (ObjectId, ObjectId),
    /// Who plays a part in the line, and which animation.
    cast: Vec<(ObjectId, u16)>,
    /// The same of the line before.
    former: Vec<(ObjectId, u16)>,
    /// Who has put its weapons away, to the end of the conversation.
    unarmed: Vec<ObjectId>,
    /// Who has taken off what it wears on its head, to the end of the conversation.
    bareheaded: Vec<ObjectId>,
    /// Whose clips come from another model, and from which.
    stunts: Vec<(ObjectId, ResRef)>,
}

/// What somebody who speaks does when the line doesn't say it, and somebody who listens. Whoever is badly hurt does it as
/// if it was in pain (K1 0x006313a0).
pub(super) const SPEAKS: [Animation; 2] = [Animation(10038), Animation(10154)];
const LISTENS: [Animation; 2] = [Animation(10030), Animation(10155)];

/// The object that a file means by a name: a participant or an actor (K1 0x005a13d0, 0x005a0240). Upper and lower case
/// count in the four names that stand for somebody else than a tag.
fn actor(world: &World, content: &Content, owner: ObjectId, partner: ObjectId, name: &str) -> Option<ObjectId> {
    let member = |place: usize| world.party.members().get(place).copied();
    match name {
        "PLAYER" => Some(partner),
        "OWNER" => Some(owner),
        "NPC1" => member(1),
        "NPC2" => member(2),
        tag => named(world, world.objects.get(owner)?, &content.encode(tag), None),
    }
}

impl Stage {
    /// The stage of a new conversation (K1 0x0062c620).
    pub fn new(world: &World, content: &Content, owner: ObjectId, partner: ObjectId, file: &Dlg) -> Self {
        let stunts = file.stunts.iter().filter_map(|stunt| {
            let name = if stunt.participant.is_empty() { "OWNER" } else { stunt.participant.as_str() };
            let actor = actor(world, content, owner, partner, name)?;
            (!stunt.model.is_empty()).then_some((actor, stunt.model))
        });
        Self { stunts: stunts.collect(), ..Self::default() }
    }

    /// Whom something is said to that names nobody: who spoke last, or the player when that is the same one
    /// (K1 0x00631d80).
    pub fn usual_listener(&self, speaker: ObjectId, player: ObjectId) -> ObjectId {
        if self.speaker.is_valid() && self.speaker != speaker { self.speaker } else { player }
    }

    fn change(&mut self, speaker: ObjectId, listener: ObjectId) {
        self.before = (self.speaker, self.listener);
        (self.speaker, self.listener) = (speaker, listener);
    }

    /// Whether somebody has put its weapons away.
    pub fn is_unarmed(&self, id: ObjectId) -> bool {
        self.unarmed.contains(&id)
    }

    /// Whether somebody has taken off what it wears on its head.
    pub fn is_bareheaded(&self, id: ObjectId) -> bool {
        self.bareheaded.contains(&id)
    }

    /// The model whose clips somebody plays.
    pub fn stunt(&self, id: ObjectId) -> Option<ResRef> {
        self.stunts.iter().find(|(actor, _)| *actor == id).map(|(_, model)| *model)
    }

    /// Which animation somebody plays in this line, when the line says it.
    pub fn part_of(&self, id: ObjectId) -> Option<Animation> {
        self.cast.iter().find(|(who, _)| *who == id).map(|(_, what)| Animation(*what))
    }

    /// Whether a creature still does what the line wants of it (K1 0x0062d570).
    pub fn is_acting(&self, world: &World, content: &Content) -> bool {
        self.cast.iter().any(|(id, _)| {
            let is_creature = world.objects.get(*id).is_some_and(|object| object.creature().is_some());
            is_creature && animation::is_acting(world, content, *id)
        })
    }
}

fn stage(world: &mut World) -> Option<&mut Stage> {
    world.dialogue.talk.as_mut().map(|talk| &mut talk.stage)
}

/// Whom the animations of a line are for.
fn cast(world: &World, content: &Content, animations: &[DlgAnimation]) -> Vec<(ObjectId, u16)> {
    let Some(talk) = &world.dialogue.talk else { return Vec::new() };
    let find = |name| actor(world, content, talk.owner(), talk.partner(), name);
    animations.iter().filter_map(|part| Some((find(&part.participant)?, part.animation))).collect()
}

/// Lets everybody do what an entry wants.
pub(super) fn play(
    world: &mut World,
    content: &Content,
    file: &Dlg,
    line: &DlgNode,
    [speaker, listener]: [ObjectId; 2],
) {
    let Some(partner) = world.dialogue.talk.as_ref().map(|talk| talk.partner()) else { return };
    let cast = cast(world, content, &line.animations);
    let actors = cast.iter().map(|(id, _)| *id);
    let everybody: Vec<ObjectId> = [speaker, listener, partner].into_iter().chain(actors).collect();
    undress(world, file, &everybody);
    if let Some(stage) = stage(world) {
        stage.change(speaker, listener);
    }
    recast(world, content, cast);
}

/// Everybody who is on the stage puts things away when the file says so (K1 0x005a0ba0, 0x005a0d10).
fn undress(world: &mut World, file: &Dlg, everybody: &[ObjectId]) {
    let is_creature = |id: &ObjectId| world.objects.get(*id).is_some_and(|object| object.creature().is_some());
    let creatures: Vec<ObjectId> = everybody.iter().copied().filter(is_creature).collect();
    let Some(stage) = stage(world) else { return };
    let lists = [(file.unequips_items, &mut stage.unarmed), (file.unequips_head, &mut stage.bareheaded)];
    for (_, list) in lists.into_iter().filter(|(is_wanted, _)| *is_wanted) {
        for id in &creatures {
            if !list.contains(id) {
                list.push(*id);
            }
        }
    }
}

/// The player has chosen a reply. Its own animations take the place of those of the line (K1 0x006339c0).
pub(super) fn reply(world: &mut World, content: &Content, reply: &DlgNode) {
    let cast = cast(world, content, &reply.animations);
    recast(world, content, cast);
}

/// Nobody plays the animations of a reply without words. But it takes the place of the line's, so the next line thinks that
/// they were played (K1 0x00633660).
pub(super) fn pass(world: &mut World, content: &Content, reply: &DlgNode) {
    let cast = cast(world, content, &reply.animations);
    if let Some(stage) = stage(world) {
        stage.cast.iter_mut().zip(cast).for_each(|(old, new)| *old = new);
    }
}

/// Changes what everybody does. Whoever goes on with the same animation isn't disturbed (K1 0x006313a0).
fn recast(world: &mut World, content: &Content, cast: Vec<(ObjectId, u16)>) {
    let Some(stage) = stage(world) else { return };
    let (speaker, listener, before) = (stage.speaker, stage.listener, stage.before);
    let old = std::mem::replace(&mut stage.cast, cast.clone());
    stage.former.clone_from(&old);
    let part = |cast: &[(ObjectId, u16)], id: ObjectId| cast.iter().find(|(who, _)| *who == id).map(|(_, what)| *what);

    let unnamed = old.iter().map(|(id, _)| *id).filter(|id| part(&cast, *id).is_none());
    let talked = [before.1, before.0].into_iter().filter(|id| part(&old, *id).is_none());
    for id in unnamed.chain(talked).collect::<Vec<_>>() {
        if can_act(world, id) {
            animation::stop_acting(world, content, id);
        }
    }
    for (id, what) in &cast {
        if part(&old, *id) != Some(*what) && can_act(world, *id) {
            animation::look_at(world, *id, None, 0.0);
            animation::act(world, content, *id, Animation(*what));
        }
    }
    for (id, what) in [(listener, LISTENS), (speaker, SPEAKS)] {
        let is_creature = world.objects.get(id).is_some_and(|object| object.creature().is_some());
        if is_creature && part(&cast, id).is_none() && can_act(world, id) {
            let is_hurt = world.objects.get(id).is_some_and(|object| animation::is_wounded(object, content));
            animation::act(world, content, id, what[usize::from(is_hurt)]);
        }
    }
}

/// Whether an object can play a part: nobody does who is dead or lies on the ground (K1 0x0062f0e0).
fn can_act(world: &World, id: ObjectId) -> bool {
    let is_creature = world.objects.get(id).map(|object| object.creature().is_some());
    is_creature.is_some_and(|is_creature| !is_creature || !combat::is_out(world, id))
}

/// The player is asked. Whoever spoke listens now, and the player's side is about to speak (K1 0x006340e0).
pub(super) fn ask(world: &mut World) {
    let party = &world.party;
    let is_there = party.contains(party.player) && !world.dialogue.leader_speaks;
    let asked = if is_there { party.player } else { party.leader() };
    if let Some(stage) = stage(world) {
        let last = stage.speaker;
        stage.change(asked, last);
    }
}

/// The picture changes, and those who talked before don't look at each other any more. A line can keep the picture of the
/// one before. Then it is still about the same two (K1 0x006306e0).
pub(super) fn look_away(world: &mut World, keeps_picture: bool) {
    let Some(stage) = stage(world) else { return };
    let before = stage.before;
    if keeps_picture && before.0.is_valid() {
        (stage.speaker, stage.listener) = before;
    }
    for id in [before.0, before.1] {
        animation::look_at(world, id, None, 0.0);
    }
}

/// The two who talk look at each other. Heads turn as far as they can, and the bodies the rest of the way (K1 0x006306e0, K2
/// 0x007c41f0).
pub(super) fn face(world: &mut World, content: &Content) {
    let Some((speaker, listener)) = stage(world).map(|stage| (stage.speaker, stage.listener)) else { return };
    for (who, whom) in [(listener, speaker), (speaker, listener)] {
        turn(world, content, who, whom);
    }
}

fn turn(world: &mut World, content: &Content, id: ObjectId, other: ObjectId) {
    /// How far away somebody can be whom others follow with their eyes.
    const REACH: f32 = 10.0;
    let (still, stiff) = (world.dialogue.still.contains(&id), world.dialogue.stiff.contains(&id));
    let (Some(object), Some(goal)) = (world.objects.get(id), world.objects.get(other)) else { return };
    let Some(creature) = object.creature() else { return };
    // Whoever can't walk can't turn either.
    if still || content.bodies().speed(creature.movement.speed).walk(creature.movement.factor) <= 0.0 {
        return;
    }
    let way = goal.position() - object.position();
    if way == Vec3::ZERO {
        return;
    }
    let neck = Neck::of(content, creature.appearance).filter(|_| !stiff && way.length_squared() <= REACH * REACH);
    let facing = neck.map_or(way, |neck| neck.facing(object.orientation, way)).truncate().extend(0.0);
    if let Some(object) = world.objects.get_mut(id).filter(|_| facing != Vec3::ZERO) {
        object.orientation = facing.normalize();
    }
    if neck.is_some() {
        animation::look_at(world, id, Some(other), REACH);
    }
}

/// How a creature turns its head.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Neck {
    /// How far it can turn it to each side, in degrees.
    arc: f32,
}

impl Neck {
    /// `None` for a creature that can't follow anybody with its eyes.
    fn of(content: &Content, appearance: i32) -> Option<Self> {
        let table = content.table("appearance")?;
        let row = usize::try_from(appearance).ok()?;
        let can = table.int(row, table.column("headtrack")) == Some(1);
        can.then(|| Self { arc: table.float(row, table.column("head_arc_h")).unwrap_or(40.0) })
    }

    /// Where the body looks when the head goes on from there to `way`.
    fn facing(self, orientation: Vec3, way: Vec3) -> Vec3 {
        let (ahead, way) = (orientation.normalize(), way.normalize());
        let angle = real::acos(f64::from(ahead.dot(way).clamp(-1.0, 1.0))).to_degrees() as f32;
        if angle <= self.arc {
            return orientation;
        }
        let is_to_the_right = way.x * ahead.y - way.y * ahead.x > 0.0;
        let rest = (angle - (self.arc + 1.0)).to_radians();
        Quat::from_rotation_z(if is_to_the_right { -rest } else { rest }) * ahead
    }
}

/// Those who talked, and those who played a part in the line before the last, do again what they did before. The others
/// go on with what they play now, which is a mistake of the original (K1 0x006332b0, 0x00631b70, 0x00631c60).
pub(super) fn clear(world: &mut World, content: &Content, stage: &Stage) {
    let talkers = [stage.speaker, stage.listener];
    for id in talkers {
        animation::look_at(world, id, None, 0.0);
    }
    for id in stage.former.iter().map(|(id, _)| *id).chain(talkers) {
        if can_act(world, id) {
            animation::stop_acting(world, content, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn degrees(facing: Vec3) -> f32 {
        real::atan2(facing.y.into(), facing.x.into()).to_degrees() as f32
    }

    #[test]
    fn a_body_turns_only_as_far_as_the_head_cannot() {
        let neck = Neck { arc: 50.0 };
        let turned = |x: f32, y: f32| degrees(neck.facing(Vec3::X, Vec3::new(x, y, 0.0)));
        assert_eq!(turned(1.0, 0.5), 0.0, "the head can do it alone");
        assert!((turned(0.0, 2.0) - 39.0).abs() < 1e-3, "one degree more than it has to: {}", turned(0.0, 2.0));
        assert!((turned(0.0, -2.0) + 39.0).abs() < 1e-3);
        assert!((turned(-3.0, 0.0).abs() - 129.0).abs() < 1e-3);
    }
}
