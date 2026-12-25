use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{Alignment, ClassId, PowerId};
use ke_script::Action;

use super::Object;
use crate::ai::Routine;
use crate::script::{Ctx, Table};

/// What only creatures have.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Creature {
    /// The row in `appearance.2da`.
    pub appearance: i32,
    /// The row in `racialtypes.2da`.
    pub race: i32,
    /// The row in `subrace.2da`.
    pub subrace: i32,
    /// 0 male, 1 female, 2 both, 3 other, 4 none.
    pub gender: i32,
    /// Its classes in the order in which it took them.
    pub classes: Vec<ClassLevel>,
    /// The Force powers it knows.
    pub powers: Vec<PowerId>,
    /// Its Force points now.
    pub force_points: i32,
    /// Which side of the Force it leans to.
    pub alignment: Alignment,
    /// The encounter that brought it in.
    pub encounter: ObjectId,
    /// When it thinks and looks around, and whom it notices.
    pub routine: Routine,
}

impl Default for Creature {
    fn default() -> Self {
        Self {
            appearance: 0,
            race: 0,
            subrace: 0,
            gender: 0,
            classes: Vec::new(),
            powers: Vec::new(),
            force_points: 0,
            alignment: Alignment::new(50),
            encounter: ObjectId::INVALID,
            routine: Routine::default(),
        }
    }
}

/// A class of a creature and how far it got there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct ClassLevel {
    /// The class.
    pub class: ClassId,
    /// The level, from 1.
    pub level: u8,
}

impl Creature {
    /// Whether texts about it use the words for a woman.
    pub fn is_female(&self) -> bool {
        self.gender == 1
    }

    /// The level of all its classes together.
    pub fn level(&self) -> i32 {
        self.classes.iter().map(|class| i32::from(class.level)).sum()
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetRacialType, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(0, |creature| creature.race));
    // For anything but a creature the original gives back the number of the object it was asked about (K1 0x00546d90).
    table.add(Action::GetSubRace, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(id.raw() as i32, |creature| creature.subrace)
    });
    table.add(Action::GetGender, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(-1, |creature| creature.gender));
    table.add(Action::GetHitDice, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(0, Creature::level));
    table.add(Action::GetClassByPosition, get_class_by_position);
    table.add(Action::GetLevelByPosition, get_level_by_position);
    table.add(Action::GetLevelByClass, get_level_by_class);
    table.add(Action::GetHasSpell, get_has_spell);
    table.add(Action::GetIsEncounterCreature, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).is_some_and(|creature| creature.encounter.is_valid())
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Creature> {
    ctx.world.objects.get(id).and_then(Object::creature)
}

/// Counts from 1. A creature without that many classes gives 255, anything else 0 (K1 0x00536ce0).
fn get_class_by_position(ctx: &mut Ctx<'_>, position: i32, id: ObjectId) -> i32 {
    of(ctx, id).map_or(0, |creature| at(creature, position).map_or(255, |class| i32::from(class.class.0)))
}

fn get_level_by_position(ctx: &mut Ctx<'_>, position: i32, id: ObjectId) -> i32 {
    of(ctx, id).and_then(|creature| at(creature, position)).map_or(0, |class| class.level.into())
}

fn at(creature: &Creature, position: i32) -> Option<ClassLevel> {
    creature.classes.get(usize::try_from(position).ok()?.checked_sub(1)?).copied()
}

/// Looks at the first two classes only.
fn get_level_by_class(ctx: &mut Ctx<'_>, class: i32, id: ObjectId) -> i32 {
    let classes = of(ctx, id).map_or(&[][..], |creature| &creature.classes);
    let found = classes.iter().take(2).rfind(|entry| i32::from(entry.class.0) == class);
    found.map_or(0, |entry| entry.level.into())
}

/// Whether the creature knows the power and has the Force points for it now (K1 0x00539440, 0x005a6e70). Alignment
/// changes the cost for members of the party only.
fn get_has_spell(ctx: &mut Ctx<'_>, power: i32, id: ObjectId) -> bool {
    let (Some(creature), Some(rules)) = (of(ctx, id), ctx.content.rules()) else { return false };
    let Some(power) = u16::try_from(power).ok().map(PowerId).filter(|power| creature.powers.contains(power)) else {
        return false;
    };
    let cost = rules.power(power).map(|power| {
        if ctx.world.party.contains(id) {
            power.cost_for(creature.alignment, rules.force_costs())
        } else {
            power.cost.into()
        }
    });
    cost.is_some_and(|cost| cost <= creature.force_points)
}
