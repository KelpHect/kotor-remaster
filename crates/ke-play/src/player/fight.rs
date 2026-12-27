//! Fights: the player orders attacks, one enemy after the other, until none is near.

use std::collections::BTreeSet;
use std::collections::btree_map::{BTreeMap, Entry};

use ke_frame::{Command, ObjectId, PlayerAction};
use ke_game::faction::{self, ENEMY};
use ke_game::movement::{self, Obstacle};
use ke_game::object::{Object, ObjectType};
use ke_game::{combat, view};
use ke_math::Vec3;
use ke_rules::FeatId;

use super::powers;
use super::remedy::Healing;
use super::using::Using;
use super::walk::{Approach, Help, hindrance};
use super::{Hands, Progress, Sight, Work};
use crate::route::{Fight, Style};

/// Who has fallen. The party fights on its own while other lines are worked on, and a fight that follows them counts those,
/// too.
#[derive(Debug, Default)]
pub(super) struct Fallen {
    module: ObjectId,
    /// Everybody who was seen lying dead in this module, with the tag in small letters and the place. Most of them vanish
    /// after a while.
    dead: BTreeMap<ObjectId, (String, Vec3)>,
    /// Who was an enemy when he was last seen alive. The dead are nobody's enemies any more.
    enemies: BTreeSet<ObjectId>,
    /// The enemies among the dead that no line has counted yet.
    new: BTreeSet<ObjectId>,
}

impl Fallen {
    /// Looks around once more.
    pub(super) fn look(&mut self, sight: Sight<'_>) {
        /// How far away somebody can fall and still belong to the player's fights, in metres.
        const NEAR: f32 = 40.0;
        let module = sight.world.module.object;
        if self.module != module {
            (self.module, self.dead, self.enemies) = (module, BTreeMap::new(), BTreeSet::new());
        }
        for creature in creatures(sight) {
            let id = creature.id();
            if !sight.world.is_dead(id) {
                if is_enemy(sight, creature) {
                    self.enemies.insert(id)
                } else {
                    self.enemies.remove(&id)
                };
            } else if let Entry::Vacant(entry) = self.dead.entry(id) {
                entry.insert((creature.tag().to_string().to_ascii_lowercase(), creature.position()));
                if self.enemies.contains(&id) && distance(sight, creature) <= NEAR {
                    self.new.insert(id);
                }
            }
        }
    }

    /// Leaves out who has just fallen, because the line that is worked on counts them itself.
    pub(super) fn skip_new(&mut self) {
        self.new.clear();
    }

    /// Where those with a tag died who are gone.
    pub(super) fn gone<'a>(&'a self, sight: Sight<'a>, tag: &'a str) -> impl Iterator<Item = Vec3> + 'a {
        let gone = self.dead.iter().filter(|(id, _)| !sight.world.objects.contains(**id));
        gone.filter(|(_, (own, _))| own.eq_ignore_ascii_case(tag)).map(|(_, (_, place))| *place)
    }
}

/// The creatures of the area that don't belong to the party.
pub(super) fn creatures(sight: Sight<'_>) -> impl Iterator<Item = &Object> {
    let world = sight.world;
    let creatures = world.objects.of_type(ObjectType::Creature).filter(|object| !world.party.contains(object.id()));
    creatures.filter(|object| world.objects.placed().contains(&object.id()))
}

/// Whether somebody is an enemy of the leader.
pub(super) fn is_enemy(sight: Sight<'_>, creature: &Object) -> bool {
    let world = sight.world;
    let (creature, leader) = (creature.id(), sight.leader());
    faction::reputation(&world.objects, &world.party, &world.factions, creature, leader) <= ENEMY
}

/// How far somebody is from the nearest member of the party that stands.
fn distance(sight: Sight<'_>, creature: &Object) -> f32 {
    let world = sight.world;
    let members = world.party.members().iter().filter(|member| !combat::is_out(world, **member));
    let places = members.filter_map(|member| world.objects.get(*member)).map(Object::position);
    let distances = places.map(|place| (place - creature.position()).truncate().length());
    distances.fold(f32::INFINITY, f32::min)
}

/// Does what is usual with the nearest target, as the key for that does: the leader attacks an enemy.
pub(super) fn attack(sight: Sight<'_>, hands: &mut Hands) -> Progress {
    /// How far away the game looks for a target, in metres.
    const REACH: f32 = 20.0;
    let far = |enemy: &Object| (enemy.position() - sight.place()).length();
    let enemies = creatures(sight).filter(|creature| {
        !sight.world.is_dead(creature.id()) && is_enemy(sight, creature) && distance(sight, creature) <= REACH
    });
    let nearest = enemies.min_by(|a, b| far(a).total_cmp(&far(b)));
    let Some(enemy) = nearest else { return Progress::Failed("no enemy is near".to_owned()) };
    hands.give(Command::Act { action: PlayerAction::Attack, target: enemy.id() });
    Progress::Done(enemy.tag().to_string())
}

/// The best of the feats that the game offers against an enemy when it is the leader's target.
fn best_feat(sight: Sight<'_>, enemy: ObjectId) -> Option<PlayerAction> {
    let target = view(sight.world, sight.content, sight.output).playing.target?;
    let offers = target.actions.iter().flatten().filter(|offer| offer.hindrance.is_none()).map(|offer| offer.action);
    best_of(&offers.collect::<Vec<_>>()).filter(|_| target.object == enemy)
}

/// The best feat among what the leader can do. More blows are better than harder ones.
fn best_of(offers: &[PlayerAction]) -> Option<PlayerAction> {
    const BEST_FIRST: [FeatId; 12] = [
        FeatId::MASTER_FLURRY,
        FeatId::MASTER_RAPID_SHOT,
        FeatId::IMPROVED_FLURRY,
        FeatId::IMPROVED_RAPID_SHOT,
        FeatId::MASTER_POWER_ATTACK,
        FeatId::MASTER_POWER_BLAST,
        FeatId::FLURRY,
        FeatId::RAPID_SHOT,
        FeatId::IMPROVED_POWER_ATTACK,
        FeatId::IMPROVED_POWER_BLAST,
        FeatId::POWER_ATTACK,
        FeatId::POWER_BLAST,
    ];
    BEST_FIRST.map(|feat| PlayerAction::Feat(feat.0)).into_iter().find(|feat| offers.contains(feat))
}

/// A line that lets the player fight.
#[derive(Debug)]
pub(super) struct Fighting {
    how: Fight,
    /// The module object at the beginning. Another one means that the party has left.
    module: ObjectId,
    /// The enemies that were near and still lived when they were last seen.
    met: BTreeSet<ObjectId>,
    fallen: BTreeSet<ObjectId>,
    /// Since when nobody is there to fight, in seconds since the line began.
    calm: Option<f32>,
    /// When the player last ordered an attack.
    last_order: f32,
    healing: Option<Healing>,
    /// How many Force points the leader had before he used the last of the powers.
    cast: Option<i32>,
    view: View,
    /// The door between the leader and an enemy that the leader opens now, and how many there were.
    door: Option<Using>,
    doors: u32,
    /// How the player brings the leader to an enemy to whom he doesn't find the way himself, and which enemy it is.
    approach: Option<(ObjectId, Approach)>,
}

impl Fighting {
    /// A fight that comes in between, against whoever attacks the party. Its victims still count for the next line.
    pub(super) fn on_the_way(style: &Style, sight: Sight<'_>, elapsed: f32) -> Self {
        /// How long the player fights before he goes on, in seconds.
        const PATIENCE: f32 = 60.0;
        let how = Fight {
            range: 20.0,
            kills: None,
            heal: style.heal.or(Some(50.0)),
            powers: Vec::new(),
            targets: Vec::new(),
            through: false,
            optional: true,
            timeout: elapsed + PATIENCE,
        };
        Self::new(how, style, sight, &mut Fallen::default())
    }

    pub(super) fn new(mut how: Fight, style: &Style, sight: Sight<'_>, before: &mut Fallen) -> Self {
        how.heal = how.heal.or(style.heal);
        if how.powers.is_empty() {
            how.powers.clone_from(&style.powers);
        }
        let counts = |id: &ObjectId| sight.world.objects.get(*id).is_none_or(|fallen| is_wanted(&how, fallen));
        let fallen = std::mem::take(&mut before.new).into_iter().filter(counts).collect();
        let (module, healing) = (sight.world.module.object, how.heal.map(Healing::new));
        Self {
            how,
            module,
            met: BTreeSet::new(),
            fallen,
            calm: None,
            last_order: -10.0,
            healing,
            cast: None,
            view: View::default(),
            door: None,
            doors: 0,
            approach: None,
        }
    }

    /// The next of the powers that the line names and the leader knows. One that costs him nothing doesn't work here, or he
    /// has too few points left for it, so it isn't tried again.
    fn next_power(&mut self, sight: Sight<'_>) -> Option<u16> {
        let points = powers::points(sight);
        if self.cast.take().is_some_and(|before| points >= before) {
            self.how.powers.pop();
        }
        self.how.powers.retain(|name| powers::known(sight, name).is_some());
        let power = powers::known(sight, self.how.powers.first()?)?;
        self.how.powers.rotate_left(1);
        self.cast = Some(points);
        Some(power)
    }

    /// Steers a leader who stands still although he is to attack. Says whether the player does that now.
    fn bring_near(&mut self, enemy: &Object, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> bool {
        let leader = sight.world.objects.get(sight.leader()).and_then(Object::creature);
        if leader.is_none_or(|leader| leader.combat.round.is_running()) {
            self.approach = None;
            return false;
        }
        let (_, approach) = match &mut self.approach {
            Some(approach) if approach.0 == enemy.id() => approach,
            other => other.insert((enemy.id(), Approach::new(1.0))),
        };
        match approach.go_on(enemy.id(), sight, hands, elapsed) {
            Help::Nothing => return false,
            Help::Steers => {}
            Help::Done => {
                hands.give(Command::Act { action: PlayerAction::Attack, target: enemy.id() });
                self.last_order = elapsed;
            }
        }
        true
    }

    /// How it went. Whoever is no enemy any more or is gone has given up, and counts like the fallen.
    fn result(&self, sight: Sight<'_>, is_over: bool) -> Progress {
        let is_left = |id: &&ObjectId| sight.world.objects.get(**id).is_some_and(|enemy| is_enemy(sight, enemy));
        let (fell, left) = (self.fallen.len(), self.met.iter().filter(is_left).count());
        let gave_up = self.met.len() - left;
        let detail = format!("{fell} fell, {gave_up} gave up, {left} are left");
        let needed = self.how.kills.unwrap_or(u32::from(!self.how.optional)) as usize;
        if is_over && fell + gave_up >= needed { Progress::Done(detail) } else { Progress::Failed(detail) }
    }
}

/// Which enemies the leader can get at. Nobody fights with those behind a wall.
#[derive(Debug, Default)]
pub(super) struct View {
    /// What the player found out about each enemy, and when, in seconds since the line began.
    known: BTreeMap<ObjectId, (f32, bool)>,
}

impl View {
    /// Whether an enemy near by whom the leader can get at attacks somebody of the party.
    pub(super) fn is_attacked(&mut self, sight: Sight<'_>, elapsed: f32) -> bool {
        /// How near an enemy has to be to the leader, in metres.
        const NEAR: f32 = 20.0;
        let party = &sight.world.party;
        let is_after_us = |enemy: &Object| {
            let targets = enemy.creature().map(|creature| creature.combat.targets).unwrap_or_default();
            party.contains(targets.attacked) || party.contains(targets.chosen)
        };
        creatures(sight).any(|enemy| {
            !sight.world.is_dead(enemy.id())
                && is_enemy(sight, enemy)
                && is_after_us(enemy)
                && (enemy.position() - sight.place()).length() <= NEAR
                && self.is_within_reach(sight, enemy, false, elapsed)
        })
    }

    /// Only a player who looks for enemies opens doors to them and goes any way there is, as to those on the floor below.
    fn is_within_reach(&mut self, sight: Sight<'_>, enemy: &Object, looks_for_them: bool, elapsed: f32) -> bool {
        /// After which time the player looks again, in seconds.
        const AGAIN: f32 = 2.0;
        /// How long a way he goes to somebody he doesn't look for, in metres.
        const FAR: f32 = 40.0;
        if let Some((_, answer)) = self.known.get(&enemy.id()).filter(|(when, _)| elapsed - when < AGAIN) {
            return *answer;
        }
        let Sight { world, content, .. } = sight;
        let (leader, eyes) = (sight.leader(), Vec3::Z * 1.5);
        let is_seen =
            movement::sees(world, content, sight.place() + eyes, enemy.position() + eyes, [leader, enemy.id()]);
        let answer = match movement::way(world, content, leader, sight.place(), enemy.position()) {
            Ok(way) => looks_for_them || length(sight.place(), &way) <= FAR,
            Err(_) => is_seen || looks_for_them && door_before(sight, enemy).is_some(),
        };
        self.known.insert(enemy.id(), (elapsed, answer));
        answer
    }
}

/// How long a way is, in metres.
fn length(from: Vec3, way: &[Vec3]) -> f32 {
    let starts = std::iter::once(&from).chain(way);
    starts.zip(way).map(|(from, to)| (*to - *from).length()).sum()
}

/// The closed door that keeps the leader from somebody, if it can be opened.
fn door_before<'a>(sight: Sight<'a>, enemy: &Object) -> Option<&'a Object> {
    let Sight { world, content, .. } = sight;
    let way = movement::way(world, content, sight.leader(), sight.place(), enemy.position());
    let Err(Obstacle::Object(id)) = way else { return None };
    let door = world.objects.get(id).filter(|object| object.door().is_some())?;
    (!door.lock().is_some_and(|lock| lock.locked)).then_some(door)
}

/// Whether the line is about this enemy.
fn is_wanted(how: &Fight, creature: &Object) -> bool {
    let has_tag = |tag: &String| creature.tag().as_bytes().eq_ignore_ascii_case(tag.as_bytes());
    how.targets.is_empty() || how.targets.iter().any(has_tag)
}

impl Work for Fighting {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        /// How long nobody may be there before the fight is over, and how long the player waits before the next order.
        const CALM: f32 = 1.5;
        const PAUSE: f32 = 0.75;
        const DOORS: u32 = 8;
        let world = sight.world;
        if self.module != world.module.object {
            let detail = format!("the party left for {}", world.module.name);
            let has_met = !self.met.is_empty() || !self.fallen.is_empty();
            return if self.how.through && has_met { Progress::Done(detail) } else { Progress::Failed(detail) };
        }
        if world.party.members().iter().all(|member| combat::is_out(world, *member)) {
            return Progress::Failed("the whole party is down".to_owned());
        }
        for id in self.met.clone() {
            if world.is_dead(id) {
                self.met.remove(&id);
                self.fallen.insert(id);
            }
        }
        let near = creatures(sight).filter(|creature| {
            !world.is_dead(creature.id())
                && is_wanted(&self.how, creature)
                && is_enemy(sight, creature)
                && distance(sight, creature) <= self.how.range
                && self.view.is_within_reach(sight, creature, !self.how.optional, elapsed)
        });
        let near: Vec<&Object> = near.collect();
        self.met.extend(near.iter().map(|enemy| enemy.id()));
        let hindrance = hindrance(sight);
        if elapsed >= self.how.timeout {
            return hindrance.map_or_else(|| self.result(sight, false), Progress::Failed);
        }
        let is_busy = hindrance.is_some();
        if let Some(healing) = self.healing.as_mut().filter(|_| !is_busy)
            && healing.tend(sight, hands)
        {
            return Progress::Going;
        }
        let nearest = near.iter().min_by(|a, b| {
            let place = |enemy: &Object| (enemy.position() - sight.place()).length();
            place(a).total_cmp(&place(b))
        });
        let Some(nearest) = nearest else {
            let since = *self.calm.get_or_insert(elapsed);
            if is_busy {
                self.calm = None;
            } else if !self.how.through && elapsed >= 1.0 && elapsed - since >= CALM {
                return self.result(sight, true);
            }
            return Progress::Going;
        };
        self.calm = None;
        if let Some(door) = self.door.as_mut().filter(|_| !is_busy) {
            if matches!(door.go_on(sight, hands, elapsed), Progress::Going) {
                return Progress::Going;
            }
            self.door = None;
        }
        if !is_busy && self.bring_near(nearest, sight, hands, elapsed) {
            return Progress::Going;
        }
        // What he was to do stays on his list when he has walked away from it, but he only goes on with it when he is asked.
        let is_at_it = |leader: &&Object| leader.tasks.waiting().next().is_some();
        let leader = world.objects.get(sight.leader()).filter(is_at_it).and_then(Object::creature);
        let has_orders = leader.is_some_and(|leader| leader.combat.list().len() > 0);
        if !is_busy && !has_orders && elapsed - self.last_order >= PAUSE {
            self.last_order = elapsed;
            match door_before(sight, nearest).filter(|_| self.doors < DOORS) {
                Some(door) => (self.door, self.doors) = (Some(Using::door(door, sight)), self.doors + 1),
                None => {
                    let power = self.next_power(sight).map(PlayerAction::Power);
                    let action = power.or_else(|| best_feat(sight, nearest.id())).unwrap_or(PlayerAction::Attack);
                    hands.give(Command::Act { action, target: nearest.id() });
                }
            }
        }
        Progress::Going
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_blows_are_better_than_harder_ones() {
        let feats = [FeatId::POWER_ATTACK, FeatId::CRITICAL_STRIKE, FeatId::FLURRY];
        let mut offers = vec![PlayerAction::Attack, PlayerAction::Bash];
        assert_eq!(best_of(&offers), None);
        offers.extend(feats.map(|feat| PlayerAction::Feat(feat.0)));
        assert_eq!(best_of(&offers), Some(PlayerAction::Feat(FeatId::FLURRY.0)));
        offers.push(PlayerAction::Feat(FeatId::MASTER_POWER_ATTACK.0));
        assert_eq!(best_of(&offers), Some(PlayerAction::Feat(FeatId::MASTER_POWER_ATTACK.0)));
    }
}
