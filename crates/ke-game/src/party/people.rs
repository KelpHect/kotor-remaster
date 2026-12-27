//! What the pages of the menu say about those who travel together.

use ke_formats::Game;
use ke_formats::gff::Gender;
use ke_frame::{AbilityView, ClassView, FigureView, NumberView, ObjectId, PersonView, PowerView, SkillView, Words};
use ke_rules::{Ability, Change, Creature, EffectKind, PowerId, Race, Save, Skill};

use crate::appearance::{self, Guise};
use crate::content::Content;
use crate::effect;
use crate::item;
use crate::object::{Object, by_rules};
use crate::portrait;
use crate::world::World;

/// The powers that the player's character sees in K2 without knowing them. Only the story teaches them (K2 0x0089aaa0).
const SECRETS: [PowerId; 7] =
    [PowerId(176), PowerId(177), PowerId(178), PowerId(179), PowerId(180), PowerId(182), PowerId(270)];

/// Whether the party is aboard its ship or in its hideout, where the pages show everybody who can come along (K1 0x0054eaa0,
/// K2 0x008abb30).
pub(crate) fn is_home(world: &World, content: &Content) -> bool {
    let homes: &[&str] = match content.game() {
        Game::K1 => &["ebo_m12aa", "tar_m02af", "ebo_m40ad"],
        Game::K2 => &["003ebo"],
    };
    homes.contains(&world.module.name.as_str())
}

/// Everybody whose pages there are. At home these are the player's character and the companions who are around, by number.
pub(crate) fn view(world: &World, content: &Content) -> Vec<PersonView> {
    let party = &world.party;
    let companions = party.companions.iter().map(|companion| companion.object).filter(|id| *id != party.player);
    let at_home = [party.player].into_iter().chain(companions);
    let people: Vec<ObjectId> = if is_home(world, content) { at_home.collect() } else { party.members.clone() };
    people.into_iter().filter_map(|id| person(world, content, id)).collect()
}

/// What the character of the player looks like without a mask, whoever leads the party.
pub fn figure_of_player(world: &World, content: &Content) -> Option<FigureView> {
    figure(world.objects.get(world.party.player)?, content)
}

/// What somebody looks like on a page. Nobody hides behind a mask there.
pub(super) fn figure(object: &Object, content: &Content) -> Option<FigureView> {
    let guise = Guise { mask: None, ..Guise::of(object, content)? };
    appearance::figure(content, &guise)
}

/// The tag of somebody in small letters.
pub(super) fn tag(object: &Object, content: &Content) -> String {
    content.code_page().decode(object.tag().as_bytes()).to_lowercase()
}

/// K1 0x006afda0.
fn person(world: &World, content: &Content, id: ObjectId) -> Option<PersonView> {
    let object = world.objects.get(id)?;
    let creature = object.creature()?;
    let sheet = &creature.sheet;
    let (right_hand, left_hand) = item::view::hands(world, content, id).unwrap_or_default();
    let mut person = PersonView {
        object: id,
        companion: world.party.companion_of(id),
        tag: tag(object, content),
        name: Words::Own(content.code_page().decode(object.full_name(content, Gender::Male).as_bytes())),
        portrait: portrait::of(content, creature).to_string(),
        is_droid: sheet.race == Race::DROID,
        classes: sheet.classes.iter().map(|it| ClassView { class: it.class.0, level: it.level }).collect(),
        experience: sheet.experience,
        alignment: sheet.alignment.value() as u8,
        hit_points: NumberView { value: object.all_hit_points(), change: creature.condition.lent_hit_points },
        max_hit_points: object.max_hit_points,
        effects: effect::icons(object, content),
        mastery: [effect::Kind::PureLight, effect::Kind::PureDark].iter().any(|kind| object.effects.has(*kind)),
        places: item::view::places(world, content, id),
        right_hand,
        left_hand,
        style: creature.membership.style,
        figure: figure(object, content),
        ..PersonView::default()
    };
    let force = NumberView { value: creature.all_force_points(), change: creature.condition.lent_force_points };
    by_rules(world, content, id, |it| {
        add_growth(&mut person, it);
        add_numbers(&mut person, it);
        let class = sheet.current_class().and_then(|levels| it.rules.class(levels.class));
        if class.is_some_and(|class| class.uses_force) {
            (person.force_points, person.max_force_points) = (Some(force), it.max_force_points());
            person.powers = powers(it, content.game() == Game::K2 && id == world.party.player);
        }
    });
    Some(person)
}

/// What somebody has learned and could learn now.
fn add_growth(person: &mut PersonView, creature: &Creature<'_>) {
    let Creature { rules, sheet, .. } = *creature;
    let level = sheet.level();
    person.can_level_up = rules.can_level_up(sheet);
    person.next_level = (level < rules.max_level()).then(|| rules.experience_after(level));
    let is_last = |level: &u8| *level >= rules.max_level() || sheet.experience < rules.experience_after(*level);
    person.possible_level = (level..=u8::MAX).find(is_last).unwrap_or(level);
    let skill = |skill| {
        let rank = i32::from(sheet.skills.get(skill));
        SkillView { rank, bonus: creature.skill(skill, None) - rank }
    };
    person.skills = Skill::ALL.into_iter().map(skill).collect();
    let feats = rules.feat_chains(|feat| creature.has_feat(feat));
    person.feats = feats.into_iter().map(|chain| chain.into_iter().map(|feat| feat.0).collect()).collect();
}

/// How well somebody fights now, and what effects have to do with it.
fn add_numbers(person: &mut PersonView, creature: &Creature<'_>) {
    let changes = creature.effects.iter().map(|effect| match effect.kind {
        EffectKind::Defence { change: Change::Increase, amount, .. } => amount,
        EffectKind::Defence { change: Change::Decrease, amount, .. } => -amount,
        _ => 0,
    });
    let defence = creature.defence();
    person.defence = NumberView { value: defence.total(), change: changes.sum() };
    person.abilities = Ability::ALL.map(|ability| {
        let score = creature.score(ability);
        let score = NumberView { value: score, change: score - i32::from(creature.sheet.abilities[ability]) };
        let mut modifier = NumberView { value: creature.modifier(ability), change: score.change };
        if ability == Ability::Dexterity {
            // Armor can leave less of it.
            modifier.value = defence.dexterity;
            if score.change == 0 {
                modifier.change = defence.dexterity - creature.dexterity();
            }
        }
        AbilityView { score, modifier }
    });
    person.saves = [Save::Fortitude, Save::Reflex, Save::Will].map(|save| {
        let value = creature.save(save, None, None);
        NumberView { value, change: value - creature.base_save(save) }
    });
}

/// What somebody can do with the Force (K1 0x006ce0f0), and what there is besides for whoever sees the secrets.
fn powers(creature: &Creature<'_>, sees_secrets: bool) -> Vec<Vec<PowerView>> {
    let Creature { rules, sheet, .. } = *creature;
    let view = |id| {
        let power = rules.power(id)?;
        let surcharge = creature.shown_surcharge(power);
        Some(PowerView { power: id.0, cost: power.cost.into(), surcharge, is_secret: !sheet.knows(id) })
    };
    let chains = rules.power_chains(|power| sheet.knows(power) || sees_secrets && SECRETS.contains(&power));
    chains.into_iter().map(|chain| chain.into_iter().filter_map(view).collect()).collect()
}
