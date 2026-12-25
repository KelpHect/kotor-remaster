//! What the screens show of fights.

use ke_formats::ResRef;
use ke_frame::{ActionView, FightNews, FightView, ObjectId, PlayerAction, Words};
use ke_rules::FeatId;

use super::{DeedKind, Order, State, attack, hates, is_helpless, state};
use crate::content::Content;
use crate::item;
use crate::object::by_rules;
use crate::power;
use crate::task::Task;
use crate::world::World;

/// The picture of an ordinary attack.
const ATTACK: &str = "i_attack";
/// The number of its name.
const ATTACK_NAME: u32 = 375;

/// The leader's fight, for as long as it has its weapons out (K1 0x005ede70, 0x0068a010).
pub(crate) fn fight(world: &World, content: &Content) -> Option<FightView> {
    let leader = world.objects.get(world.party.leader())?;
    let creature = leader.creature().filter(|creature| creature.manner.is_ready())?;
    let state = &creature.combat;
    let is_acting = state.round.is_running() && state.round.has_acted();
    let works = |task: &Task| matches!(task, Task::Combat(Order::Fight | Order::Attack(_) | Order::Reach(_)));
    let deed = || match leader.tasks.waiting().next() {
        Some(task @ Task::Item(item::Order::Use(_))) => task_icon(world, content, task),
        _ => deed_icon(content, state),
    };
    let mut queue: Vec<ResRef> = is_acting.then(deed).flatten().into_iter().collect();
    if is_acting || leader.tasks.waiting().any(works) {
        queue.extend(state.list().filter_map(|task| task_icon(world, content, task)));
        if queue.is_empty() {
            queue.extend(ResRef::new(ATTACK));
        }
    }
    let news = if is_helpless(world, leader.id()) {
        FightNews::Debilitated
    } else if state.closes_in {
        FightNews::Closing
    } else {
        FightNews::Engaged
    };
    Some(FightView { queue, is_acting, news })
}

fn deed_icon(content: &Content, state: &State) -> Option<ResRef> {
    match (state.deed.kind, state.deed.power) {
        (Some(DeedKind::Power), Some(power)) => content.rules()?.power(power).map(|power| power.icon),
        _ => attack_icon(content, state.deed.feat),
    }
}

fn attack_icon(content: &Content, feat: Option<FeatId>) -> Option<ResRef> {
    match feat {
        Some(feat) => content.rules()?.feat(feat).map(|feat| feat.icon),
        None => ResRef::new(ATTACK),
    }
}

/// The picture of something in the list (K1 0x00686fb0).
fn task_icon(world: &World, content: &Content, task: &Task) -> Option<ResRef> {
    match task {
        Task::Combat(Order::Attack(assault)) => attack_icon(content, assault.feat),
        Task::Power(power::Order::Begin(casting) | power::Order::Cast(casting, _)) => {
            content.rules()?.power(casting.what.power).map(|power| power.icon)
        }
        Task::Item(item::Order::PutOn { .. }) => ResRef::new("i_equip"),
        Task::Item(item::Order::TakeOff { .. }) => ResRef::new("i_unequip"),
        Task::Item(item::Order::SwitchWeapons) => ResRef::new("i_swtchwpn"),
        Task::Item(item::Order::Use(usage)) => item::icon(content, world.objects.get(usage.item)?.item()?),
        _ => None,
    }
}

/// What the leader can do to an enemy, in the three slots of the target menu: the special attacks for its weapon and an
/// ordinary one, then Force powers, then grenades (K1 0x00619950, 0x00619b10). Nothing for
/// somebody who isn't an enemy.
pub fn offers(world: &World, content: &Content, target: ObjectId) -> [Vec<ActionView>; 3] {
    let id = world.party.leader();
    let (Some(leader), Some(rules)) = (world.objects.get(id), content.rules()) else { return Default::default() };
    let is_creature = state(&world.objects, target).is_some();
    if world.area.restricted || !is_creature || !hates(world, target, id) {
        return Default::default();
    }
    let is_shooting = attack::is_shooting(world, content, leader);
    let lines = if is_shooting {
        [FeatId::POWER_BLAST, FeatId::RAPID_SHOT, FeatId::SNIPER_SHOT]
    } else {
        [FeatId::CRITICAL_STRIKE, FeatId::FLURRY, FeatId::POWER_ATTACK]
    };
    let known = lines.into_iter().filter_map(|first| {
        // The best one that the leader knows, also when it has learnt that without the ones before.
        let next = |feat: &FeatId| rules.feat(*feat).and_then(|feat| feat.successor);
        let line = std::iter::successors(Some(first), next);
        let best = by_rules(world, content, id, |it| line.filter(|feat| it.has_feat(*feat)).last())??;
        let feat = rules.feat(best)?;
        Some(ActionView {
            action: PlayerAction::Feat(best.0),
            name: Words::Number(feat.name),
            icon: feat.icon,
            count: 1,
            hindrance: None,
        })
    });
    let plain = ResRef::new(ATTACK).map(|icon| ActionView {
        action: PlayerAction::Attack,
        name: Words::Number(ATTACK_NAME),
        icon,
        count: 1,
        hindrance: None,
    });
    [known.chain(plain).collect(), power::hostile(world, content, target), item::grenades(world, content)]
}
