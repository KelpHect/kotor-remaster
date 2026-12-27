//! What the leader has before it: what can become its target, which of that is the target, what the player can do with it,
//! and what the leader does then.
//!
//! The original chooses the target where it draws, once for each picture. Here every step does it, after everybody has had
//! a turn. What the player asks for then goes by the target of the step before, which is the one that he has seen.

use ke_formats::{Game, ResRef};
use ke_frame::{
    ActionView, Alert, Hindrance, Lesson, NearbyKind, NearbyView, Notice, ObjectId, PlayerAction, TargetView, Words,
};
use ke_math::Vec3;
use ke_math::real::atan2;
use ke_reflect::Reflect;
use ke_rules::{BaseItem, Skill, Slot};

use crate::animation;
use crate::cinema;
use crate::clock::Time;
use crate::combat;
use crate::content::Content;
use crate::door::Leaf;
use crate::effect;
use crate::faction::{ENEMY, FRIEND, reputation};
use crate::item;
use crate::messages;
use crate::movement::{EYES, View};
use crate::object::handling::{self, Deed};
use crate::object::{Object, by_rules};
use crate::power;
use crate::script::Ctx;
use crate::task::{self, Task};
use crate::trap;
use crate::world::World;

/// The target of the leader, and what it knows of enemies around it.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "LeaderTarget")]
pub struct Target {
    /// The object.
    object: ObjectId,
    /// Since when it is out of sight.
    lost: Option<Time>,
    /// Until when the leader still looks at it although it has fallen, while others go on fighting.
    farewell: Option<Time>,
    /// Until when the sight of an enemy is no news.
    warned: Option<Time>,
    /// Until when the sight of a mine is no news.
    warned_of_mines: Option<Time>,
}

/// Something near the leader that can become its target.
#[derive(Clone, Copy, Debug)]
struct Near<'a> {
    object: &'a Object,
    kind: NearbyKind,
    is_hostile: bool,
    /// How far it is away, in metres.
    distance: f32,
    /// Whether it is before the leader: within thirty degrees to each side, as seen from four metres behind.
    is_before: bool,
}

/// How long a target stays the target when it is out of sight, in milliseconds.
const PATIENCE: u64 = 1000;

/// How long the leader looks at a target that has fallen, in milliseconds.
const FAREWELL: u64 = 1500;

/// How long the leader has to see no enemy for the next one to be news, in milliseconds.
const CALM: u64 = 10_000;

/// The lesson about enemies.
const ENEMIES: Lesson = Lesson(21);

impl Target {
    /// The object, or none.
    pub fn object(&self) -> ObjectId {
        self.object
    }

    /// Makes another object the target.
    pub(crate) fn set(&mut self, object: ObjectId) {
        (self.object, self.lost) = (object, None);
    }
}

/// Everything near the leader that can become its target, in the order in which the keys go through it: all the way around
/// to the left (K1 0x004fc4c0, K2 0x0057be40).
fn nearby<'a>(world: &'a World, content: &Content, leader: &Object) -> Vec<Near<'a>> {
    /// How near an enemy has to be, in metres.
    const ENEMY_REACH: f32 = 30.0;
    // Of everything else K2 only looks at what is nearer than that.
    let reach = if content.game() == Game::K1 { ENEMY_REACH } else { 10.0 };
    let (place, facing) = (leader.position(), leader.orientation);
    let angle = |way: Vec3| f64::to_degrees(atan2((-way.x).into(), way.y.into())) as f32;
    let behind = place - facing.normalize_or_zero() * 4.0;
    let others = world.objects.placed().iter().filter_map(|id| world.objects.get(*id));
    let mut found: Vec<(f32, Near<'a>)> = Vec::new();
    for object in others.filter(|object| object.id() != leader.id()) {
        let way = object.position() - place;
        let distance = way.length();
        if distance >= ENEMY_REACH {
            continue;
        }
        let Some((kind, is_hostile)) = kind(world, leader, object) else { continue };
        if distance >= if is_hostile { ENEMY_REACH } else { reach } {
            continue;
        }
        // What is less than a degree to the right counts as straight ahead.
        let turn = (angle(way) - angle(facing)).rem_euclid(360.0);
        let turn = if turn > 359.0 { turn - 360.0 } else { turn };
        let from_behind = (object.position() - behind).normalize_or_zero();
        let is_before = way.dot(facing) >= 0.0 && from_behind.dot(facing) > 0.866;
        found.push((turn, Near { object, kind, is_hostile, distance, is_before }));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, near)| near).collect()
}

/// What kind of target an object can be for the leader, and whether it is an enemy. Most objects can't be one
/// (K1 0x004f2c30).
fn kind(world: &World, leader: &Object, object: &Object) -> Option<(NearbyKind, bool)> {
    let opinion = || reputation(&world.objects, &world.party, &world.factions, leader.id(), object.id());
    if object.creature().is_some() {
        let noticed = leader.creature()?.routine.senses.of(object.id());
        let is_seen = !combat::is_out(world, object.id()) && noticed.is_some_and(|noticed| noticed.seen);
        is_seen.then(|| (NearbyKind::Creature, opinion() <= ENEMY))
    } else if let Some(door) = object.door() {
        (door.leaf() == Leaf::Closed && !door.fixed).then_some((NearbyKind::Door, false))
    } else if let Some(mine) = object.trap() {
        let is_known = mine.is_noticed_by(leader.id()) || object.faction == leader.faction || opinion() >= FRIEND;
        is_known.then(|| (NearbyKind::Mine, opinion() <= ENEMY))
    } else {
        let placeable = object.placeable().filter(|placeable| placeable.usable)?;
        let kind = match &placeable.contents {
            contents if contents.is_corpse => NearbyKind::Body,
            contents if contents.is_container => NearbyKind::Container,
            _ => NearbyKind::Placeable,
        };
        Some((kind, placeable.hostile && opinion() <= ENEMY))
    }
}

/// Whether the leader sees something near it.
fn sees(view: &View<'_>, content: &Content, leader: &Object, object: &Object) -> bool {
    let height = object.placeable().and_then(|placeable| {
        let table = content.table("placeables")?;
        table.float(usize::try_from(placeable.appearance).ok()?, table.column("canseeheight"))
    });
    let to = object.position() + Vec3::Z * height.unwrap_or(EYES.z);
    view.shows(leader.position() + EYES, to, object.id())
}

fn fights(leader: &Object) -> bool {
    leader.creature().is_some_and(|creature| creature.combat.is_alert())
}

fn is_enemy(thing: &Near<'_>) -> bool {
    thing.is_hostile && thing.kind == NearbyKind::Creature
}

/// Chooses the target of the leader, except while the player can't do anything (K1 0x00602eb0).
pub(crate) fn choose(ctx: &mut Ctx<'_>) {
    /// How far away the leader's head follows it, in metres.
    const GAZE: f32 = 10.0;
    if !ctx.world.dialogue.is_active() && cinema::fade_view(ctx.world).is_none() {
        ctx.world.target = choice(ctx.world, ctx.content, &mut ctx.output.notices);
        // K1 0x005f9c60.
        let target = Some(ctx.world.target.object).filter(|target| ctx.world.objects.contains(*target));
        animation::look_at(ctx.world, ctx.world.party.leader(), target, GAZE);
    }
}

/// The player's choice stays as long as it is near and in sight. An enemy who is news takes its place, and otherwise it is
/// what is nearest before the leader (K1 0x005fa5a0).
fn choice(world: &World, content: &Content, notices: &mut Vec<Notice>) -> Target {
    let Some(leader) = world.objects.get(world.party.leader()) else { return Target::default() };
    let now = world.clock.now();
    let mut target = world.target.clone();
    let near = nearby(world, content, leader);
    let view = View::new(world, content);
    let sees = |object: &Object| sees(&view, content, leader, object);
    let is_fighting = fights(leader);
    let has_enemy = near.iter().any(is_enemy);

    let mut stays = near.iter().any(|thing| thing.object.id() == target.object);
    if has_enemy && is_fighting && !stays {
        let has_fallen = world.objects.contains(target.object) && combat::is_out(world, target.object);
        target.farewell = match target.farewell {
            _ if !has_fallen => None,
            None => Some(now + FAREWELL),
            Some(end) => Some(end).filter(|end| now < *end),
        };
        stays = target.farewell.is_some();
    } else {
        target.farewell = None;
    }

    let in_sight = |is_mine: bool| {
        let is_one = |thing: &&Near<'_>| thing.is_hostile && (thing.kind == NearbyKind::Mine) == is_mine;
        near.iter().filter(is_one).find(|thing| sees(thing.object))
    };
    // Whatever comes into sight during a pause is never news.
    let news = |warned: &mut Option<Time>, is_mine: bool| {
        let seen = in_sight(is_mine);
        if seen.is_none() {
            *warned = warned.filter(|until| now <= *until);
        }
        seen.filter(|_| warned.replace(now + CALM).is_none() && !world.clock.is_paused())
    };
    let enemy = news(&mut target.warned, false);
    let mine = if enemy.is_none() { news(&mut target.warned_of_mines, true) } else { None };
    if let Some(thing) = enemy.or(mine) {
        notices.extend(enemy.map(|_| Notice::Lesson(ENEMIES)));
        if !is_fighting {
            notices.push(Notice::Alert(if enemy.is_some() { Alert::EnemySighted } else { Alert::MineSighted }));
        }
        target.set(thing.object.id());
        stays = true;
    }

    if stays && world.objects.get(target.object).is_some_and(&sees) {
        target.lost = None;
    } else if !stays || now.since(*target.lost.get_or_insert(now)) >= PATIENCE {
        let mut before: Vec<&Near<'_>> = near.iter().filter(|thing| thing.is_before).collect();
        before.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let next = if is_fighting && has_enemy {
            let enemies = before.iter().copied().chain(&near).filter(|thing| thing.is_hostile);
            // Without an enemy in sight it is the nearest thing, whether that can be seen or not.
            let other = || before.iter().copied().find(|thing| !thing.is_hostile);
            enemies.into_iter().find(|thing| sees(thing.object)).or_else(other)
        } else {
            before.into_iter().find(|thing| sees(thing.object))
        };
        target.set(next.map(|thing| thing.object.id()).unwrap_or_default());
    }
    target
}

/// Makes the next thing that the leader sees its target, or the one before.
pub(crate) fn go_on(world: &mut World, content: &Content, backwards: bool) {
    if let Some(next) = next(world, content, backwards) {
        world.target.set(next);
    }
}

/// In a fight only enemies count, when there is one (K1 0x005fb050).
fn next(world: &World, content: &Content, backwards: bool) -> Option<ObjectId> {
    let leader = world.objects.get(world.party.leader())?;
    let view = View::new(world, content);
    let sees = |object: &Object| sees(&view, content, leader, object);
    let mut near = nearby(world, content, leader);
    near.retain(|thing| sees(thing.object));
    if backwards {
        near.reverse();
    }
    let only_enemies = fights(leader) && near.iter().any(is_enemy);
    let first = near.iter().position(|thing| thing.object.id() == world.target.object).map_or(0, |at| at + 1);
    let mut others = near.iter().cycle().skip(first).take(near.len());
    others.find(|thing| !only_enemies || is_enemy(thing)).map(|thing| thing.object.id())
}

/// What the display shows of everything that can become the target, and of the target.
pub(crate) fn view(world: &World, content: &Content) -> (Vec<NearbyView>, Option<TargetView>) {
    let Some(leader) = world.objects.get(world.party.leader()) else { return Default::default() };
    let view = View::new(world, content);
    let sees = |object: &Object| sees(&view, content, leader, object);
    let near = nearby(world, content, leader);
    let target = near.iter().find(|thing| thing.object.id() == world.target.object);
    let nearby = near.iter().filter(|thing| sees(thing.object)).map(Near::view).collect();
    (nearby, target.map(|thing| thing.target_view(world, content, leader)))
}

impl Near<'_> {
    fn view(&self) -> NearbyView {
        let Self { object, kind, is_hostile, distance, .. } = *self;
        // K1 0x0060ff30.
        let is_tall = [&b"zaalbar"[..], b"hk47"].contains(&object.tag().as_bytes());
        let height = match kind {
            NearbyKind::Creature => {
                if is_tall {
                    2.0
                } else {
                    1.75
                }
            }
            _ => 0.0,
        };
        NearbyView { object: object.id(), kind, is_hostile, distance, height }
    }

    fn target_view(&self, world: &World, content: &Content, leader: &Object) -> TargetView {
        let object = self.object;
        let remark = world.messages.remark(object.id()).map(str::to_owned);
        let actions = self.actions(world, content, leader);
        TargetView {
            object: object.id(),
            name: Words::Own(remark.unwrap_or_else(|| messages::name(world, content, object))),
            hit_points: object.all_hit_points(),
            max_hit_points: object.max_hit_points,
            is_poisoned: effect::is_poisoned(object),
            usual: self.usual(world, leader, &actions),
            actions,
        }
    }

    /// What a click does (K1 0x00620620).
    fn usual(&self, world: &World, leader: &Object, actions: &[Vec<ActionView>; 3]) -> Option<PlayerAction> {
        let is_free = self.hindrance(world, leader).is_none();
        match self.kind {
            NearbyKind::Creature if self.is_hostile => (!world.area.restricted).then_some(PlayerAction::Attack),
            // K2 0x007b40f0.
            NearbyKind::Creature if self.object.effects.has(effect::Kind::FactionChange) => None,
            NearbyKind::Creature => Some(PlayerAction::Talk),
            NearbyKind::Door => Some(PlayerAction::Open),
            NearbyKind::Placeable => Some(PlayerAction::Use),
            NearbyKind::Container => is_free.then_some(PlayerAction::Use),
            NearbyKind::Body => {
                let has_things = self.object.placeable().is_some_and(|body| body.contents.is_container);
                (has_things && is_free).then_some(PlayerAction::Use)
            }
            NearbyKind::Mine => actions.iter().flatten().next().map(|offer| offer.action),
        }
    }

    /// What the three slots offer. For something locked that is to break it open and to pick its lock, for a mine to make it
    /// harmless and to take it along. K2 also lets mines break locks (K1 0x00684410, 0x006837d0, 0x00691f00, K2 0x0087bec0,
    /// 0x00842d40).
    fn actions(&self, world: &World, content: &Content, leader: &Object) -> [Vec<ActionView>; 3] {
        if self.kind == NearbyKind::Creature {
            return combat::offers(world, content, self.object.id());
        }
        let mut slots = [const { Vec::new() }; 3];
        if self.kind == NearbyKind::Placeable && self.is_hostile {
            // A gun turret. K2 also lets the leader throw something at it (K1 0x00619c20, K2 0x0077e370).
            slots[1] = power::hostile(world, content, self.object.id());
            if content.game() == Game::K2 {
                slots[2] = item::grenades(world, content);
            }
            return slots;
        }
        let offer = |action, name, icon| ActionView { action, name, icon, count: 1, hindrance: None };
        let icon = |name| ResRef::new(name).unwrap_or_default();
        if self.kind == NearbyKind::Mine {
            let (leader, mine) = (leader.id(), self.object.id());
            if self.is_hostile && trap::can_disable(world, content, leader, mine) {
                slots[0].push(offer(PlayerAction::DisableMine, Words::Number(370), icon("i_disablemine")));
            }
            if trap::can_recover(world, content, leader, mine) {
                slots[1].push(offer(PlayerAction::RecoverMine, Words::Number(1531), icon("i_recovermine")));
            }
            return slots;
        }
        let Some(lock) = self.object.lock().filter(|lock| lock.locked) else { return slots };
        let is_door = self.kind == NearbyKind::Door;
        if !self.object.plot {
            let has_saber = is_door && content.game() == Game::K2 && holds_lightsaber(world, content, leader);
            if has_saber {
                slots[0].push(offer(PlayerAction::CutOpen, Words::Number(48208), icon("i_doorsaber")));
            } else if !world.area.restricted {
                let bash = offer(PlayerAction::Bash, Words::Number(368), icon("i_attack"));
                slots[0].push(ActionView { hindrance: self.hindrance(world, leader), ..bash });
            }
        }
        // A box doesn't say before that it needs its key.
        let can_be_picked = if is_door { !lock.key_required } else { self.kind != NearbyKind::Placeable };
        let knows = || by_rules(world, content, leader.id(), |creature| creature.can_use_skill(Skill::Security));
        if let Some(rules) = content.rules().filter(|_| can_be_picked && knows() == Some(true)) {
            let skill = rules.skill(Skill::Security);
            slots[1].push(offer(PlayerAction::Unlock, Words::Number(skill.name), skill.icon));
            if content.game() == Game::K2 {
                slots[1].extend(spikes(world, content));
            }
        }
        slots[2] = item::charges(world, content, leader.id(), self.object);
        slots
    }

    /// While the player's character lies on the ground, its companions only open what the whole party may use.
    fn hindrance(&self, world: &World, leader: &Object) -> Option<Hindrance> {
        let player = world.party.player;
        let is_alone = leader.id() != player && combat::is_down(world, player);
        let is_container = self.object.placeable().is_some_and(|placeable| placeable.contents.is_container);
        (is_alone && is_container && !self.object.talker.with_anybody).then_some(Hindrance::PlayerFallen)
    }
}

/// The spikes of the party. Only K2 offers them for a lock (0x0058a610).
fn spikes(world: &World, content: &Content) -> Vec<ActionView> {
    const TOOL: u8 = 27;
    const PICKS_LOCKS: u16 = 37;
    let offer = |id: ObjectId| {
        let item = world.objects.get(id)?.item()?;
        let is_spike = content.rules()?.base_item(item.base)?.item_type == TOOL
            && item.active().any(|property| property.what.name == PICKS_LOCKS);
        let view = item::action(world, content, id).filter(|_| is_spike)?;
        Some(ActionView { count: view.count.max(item.charges.into()), ..view })
    };
    world.supplies.items.items().iter().filter_map(|id| offer(*id)).collect()
}

/// K2 0x0087bec0.
fn holds_lightsaber(world: &World, content: &Content, leader: &Object) -> bool {
    let weapon = leader.creature().and_then(|creature| creature.goods.worn.get(Slot::RightWeapon));
    let base = weapon.and_then(|weapon| content.rules()?.base_item(world.objects.get(weapon)?.item()?.base));
    base.is_some_and(BaseItem::is_lightsaber)
}

/// The leader does something with a door or a placeable (K1 0x005254c0).
pub(crate) fn act(ctx: &mut Ctx<'_>, action: PlayerAction, thing: ObjectId) {
    let id = ctx.world.party.leader();
    let Some(object) = ctx.world.objects.get(thing) else { return };
    let is_locked = object.lock().is_some_and(|lock| lock.locked);
    let deed = match action {
        PlayerAction::Open => object.door().map(|door| match door.goal() {
            Leaf::Closed => Deed::Open,
            _ => Deed::Close,
        }),
        PlayerAction::Use => object.placeable().map(|_| Deed::Use),
        PlayerAction::Unlock => is_locked.then_some(Deed::Unlock { tool: None }),
        PlayerAction::CutOpen => is_locked.then_some(Deed::CutOpen),
        _ => None,
    };
    let is_door = object.door().is_some();
    let Some(deed) = deed else { return };
    let Some(leader) = ctx.world.objects.get(id).filter(|leader| leader.commandable) else { return };
    // For a door it drops everything else. Before it goes to a box it finishes what it does with another thing, but no
    // fight and no walk.
    if is_door || !leader.tasks.waiting().any(is_finished_first) {
        task::clear(ctx.world, id);
    }
    handling::order(ctx, id, deed, thing);
}

/// K1 0x004ebb70.
fn is_finished_first(task: &Task) -> bool {
    matches!(task, Task::Handle(_) | Task::Item(_))
}
