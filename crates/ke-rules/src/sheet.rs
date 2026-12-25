use ke_reflect::Reflect;

use crate::{Abilities, Alignment, ClassId, FeatId, PowerId, Race, Save, Skill};

/// What a creature is by itself: everything about it that is stored and not worked out.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Sheet {
    pub race: Race,
    pub subrace: u8,
    /// The scores without race, items and effects.
    pub abilities: Abilities,
    /// In the order in which they were taken. The last one is the class that gains levels.
    pub classes: Vec<ClassLevels>,
    /// The feats that were learned, without those that items give.
    pub feats: Vec<FeatId>,
    pub skills: SkillRanks,
    /// Skill points that are left over.
    pub skill_points: u16,
    pub alignment: Alignment,
    pub experience: u32,
    /// The part of the defence that is skin.
    pub natural_defence: u8,
    pub save_bonuses: SaveBonuses,
    pub growth: Growth,
    /// K2: Force points that scripts have given it on top of its most.
    pub bonus_force_points: i32,
}

/// The levels in one class.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct ClassLevels {
    pub class: ClassId,
    pub level: u8,
    /// Levels that an enemy has drained.
    pub drained: u8,
    /// The powers that were learned with the class.
    pub powers: Vec<PowerId>,
}

/// The ranks of all skills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct SkillRanks([i8; Skill::ALL.len()]);

/// What the template of a creature adds to its saving throws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct SaveBonuses {
    pub fortitude: i8,
    pub reflex: i8,
    pub will: i8,
}

/// Where the hit points and Force points of a creature come from.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum Growth {
    /// The main character remembers the dice of every level, and each level gives at least one point.
    Levels(Vec<LevelDice>),
    /// Everyone else has a total from the template, to which every level gained later adds its dice.
    Total { hit_points: i32, force_points: i32 },
}

/// The dice of one level. They are never rolled, but they stay what they were when the class changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct LevelDice {
    pub hit_die: u8,
    /// 0 for a class without the Force.
    pub force_die: u8,
}

impl Default for Sheet {
    /// A human with 10 in every ability who has no class and has learned nothing.
    fn default() -> Self {
        Self {
            race: Race::HUMAN,
            subrace: 0,
            abilities: Abilities::new([10; 6]),
            classes: vec![],
            feats: vec![],
            skills: SkillRanks::default(),
            skill_points: 0,
            alignment: Alignment::NEUTRAL,
            experience: 0,
            natural_defence: 0,
            save_bonuses: SaveBonuses::default(),
            growth: Growth::Total { hit_points: 1, force_points: 0 },
            bonus_force_points: 0,
        }
    }
}

impl Sheet {
    /// The character level: the levels of all classes. K1 0x005a5fd0.
    pub fn level(&self) -> u8 {
        self.classes.iter().map(|entry| entry.level).sum()
    }

    /// The character level without the levels that were drained.
    pub fn level_after_drain(&self) -> u8 {
        self.classes.iter().map(|entry| entry.level.saturating_sub(entry.drained)).sum()
    }

    /// The class that gains levels.
    pub fn current_class(&self) -> Option<&ClassLevels> {
        self.classes.last()
    }

    /// Whether it is the character that the player made, who gains levels by other rules than everyone else.
    pub fn is_player(&self) -> bool {
        matches!(self.growth, Growth::Levels(_))
    }

    /// Adds a feat unless it is known.
    pub(crate) fn learn(&mut self, feat: FeatId) {
        if !self.feats.contains(&feat) {
            self.feats.push(feat);
        }
    }

    /// Adds a power to the class that gains levels.
    pub(crate) fn learn_power(&mut self, power: PowerId) {
        if let Some(entry) = self.classes.last_mut() {
            entry.powers.push(power);
        }
    }

    /// Whether `power` was learned, with any class.
    pub fn knows(&self, power: PowerId) -> bool {
        self.classes.iter().any(|entry| entry.powers.contains(&power))
    }
}

impl SkillRanks {
    /// From the ranks in the order of the skills.
    pub const fn new(ranks: [i8; Skill::ALL.len()]) -> Self {
        Self(ranks)
    }

    /// The rank of `skill`.
    pub fn get(&self, skill: Skill) -> i8 {
        self.0[skill as usize]
    }

    /// Sets the rank of `skill`.
    pub fn set(&mut self, skill: Skill, rank: i8) {
        self.0[skill as usize] = rank;
    }
}

impl SaveBonuses {
    /// The bonus to `save`.
    pub fn get(self, save: Save) -> i32 {
        match save {
            Save::Fortitude => self.fortitude.into(),
            Save::Reflex => self.reflex.into(),
            Save::Will => self.will.into(),
        }
    }
}
